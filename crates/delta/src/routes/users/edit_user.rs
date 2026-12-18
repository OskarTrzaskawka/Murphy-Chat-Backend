use murphy_database::FieldsUser;
use murphy_database::{util::reference::Reference, Database, File, PartialUser, User, UserLook, UserPrivacy};
use murphy_models::v0;
use murphy_result::{create_error, Result};
use rocket::serde::json::Json;
use rocket::State;
use validator::Validate;

/// # Edit User
///
/// Edit currently authenticated user.
#[openapi(tag = "User Information")]
#[patch("/<target>", data = "<data>")]
pub async fn edit(
    db: &State<Database>,
    mut user: User,
    target: Reference<'_>,
    data: Json<v0::DataEditUser>,
) -> Result<Json<v0::User>> {
    let data = data.into_inner();
    data.validate().map_err(|error| {
        create_error!(FailedValidation {
            error: error.to_string()
        })
    })?;

    // Filter out invalid edit fields
    if !user.privileged && (data.badges.is_some() || data.flags.is_some()) {
        return Err(create_error!(NotPrivileged));
    }

    if let Some(name) = &data.display_name {
        if User::looks_official(name) && !user.may_look_official(db).await? {
            return Err(create_error!(InvalidUsername));
        }
    }

    // Checked against whoever sends this, so it covers the bots they own
    if let Some(avatar) = &data.avatar {
        File::check_animation(db, "avatars", avatar, user.has_premium().await).await?;
    }
    if let Some(background) = data.profile.as_ref().and_then(|p| p.background.as_ref()) {
        File::check_animation(db, "backgrounds", background, user.has_premium().await).await?;
    }

    if let Some(look) = &data.look {
        if !user.has_premium().await {
            return Err(create_error!(PremiumRequired));
        }
        if !UserLook::from(look.clone()).is_valid() {
            return Err(create_error!(InvalidProperty));
        }
    }

    // If we want to edit a different user than self, ensure we have
    // permissions and subsequently replace the user in question
    if target.id != "@me" && target.id != user.id {
        let target_user = target.as_user(db).await?;
        let is_bot_owner = target_user
            .bot
            .as_ref()
            .map(|bot| bot.owner == user.id)
            .unwrap_or_default();

        if !is_bot_owner && !user.privileged {
            return Err(create_error!(NotPrivileged));
        }

        user = target_user;
    }

    // Exit out early if nothing is changed
    if data.display_name.is_none()
        && data.pronouns.is_none()
        && data.status.is_none()
        && data.profile.is_none()
        && data.look.is_none()
        && data.privacy.is_none()
        && data.avatar.is_none()
        && data.badges.is_none()
        && data.flags.is_none()
        && data.remove.is_empty()
    {
        return Ok(Json(user.into_self(false).await));
    }

    // 1. Remove fields from object
    if data.remove.contains(&v0::FieldsUser::Avatar) {
        if let Some(avatar) = &user.avatar {
            db.mark_attachment_as_deleted(&avatar.id).await?;
        }
    }

    if data.remove.contains(&v0::FieldsUser::ProfileBackground) {
        if let Some(profile) = &user.profile {
            if let Some(background) = &profile.background {
                db.mark_attachment_as_deleted(&background.id).await?;
            }
        }
    }

    for field in &data.remove {
        let field: FieldsUser = field.clone().into();
        user.remove_field(&field);
    }

    let mut partial: PartialUser = PartialUser {
        display_name: data.display_name,
        pronouns: data.pronouns,
        badges: data.badges,
        flags: data.flags,
        look: data.look.map(Into::into),
        privacy: data.privacy.map(|privacy| UserPrivacy {
            replies: user
                .privacy
                .as_ref()
                .map(|privacy| privacy.replies.clone())
                .unwrap_or_default(),
            ..privacy.into()
        }),
        ..Default::default()
    };

    // 2. Apply new avatar
    if let Some(avatar) = data.avatar {
        partial.avatar = Some(File::use_user_avatar(db, &avatar, &user.id, &user.id).await?);
    }

    // 3. Apply new status
    if let Some(status) = data.status {
        let mut new_status = user.status.take().unwrap_or_default();
        if let Some(text) = status.text {
            new_status.text = Some(text);
        }

        if let Some(presence) = status.presence {
            new_status.presence = Some(presence.into());
        }

        partial.status = Some(new_status);
    }

    // 4. Apply new profile
    if let Some(profile) = data.profile {
        let mut new_profile = user.profile.take().unwrap_or_default();
        if let Some(content) = profile.content {
            new_profile.content = Some(content);
        }

        if let Some(background) = profile.background {
            new_profile.background =
                Some(File::use_background(db, &background, &user.id, &user.id).await?);
        }

        partial.profile = Some(new_profile);
    }

    user.update(
        db,
        partial,
        data.remove.into_iter().map(Into::into).collect(),
    )
    .await?;

    Ok(Json(user.into_self(false).await))
}

#[cfg(test)]
mod test {
    use crate::{rocket, util::test::TestHarness};
    use iso8601_timestamp::Timestamp;
    use murphy_database::{FileHash, Metadata};
    use murphy_models::v0;
    use rocket::http::{Header, Status};

    #[rocket::async_test]
    async fn moving_avatar_needs_premium() {
        let harness = TestHarness::new().await;
        let (_, session, user) = harness.new_user().await;

        for (name, animated) in [("still", false), ("moving", true)] {
            let hash = FileHash {
                id: format!("{name}-{}", user.id),
                processed_hash: format!("{name}-{}", user.id),
                created_at: Timestamp::now_utc(),
                bucket_id: "bucket".into(),
                path: name.into(),
                iv: "".into(),
                metadata: Metadata::Image {
                    width: 1,
                    height: 1,
                    thumbhash: None,
                    animated: Some(animated),
                },
                content_type: "image/gif".into(),
                size: 1,
            };
            harness.db.insert_attachment_hash(&hash).await.unwrap();
            harness
                .db
                .insert_attachment(&hash.into_file(
                    format!("{name}-{}", user.id),
                    "avatars".into(),
                    "a.gif".into(),
                    user.id.clone(),
                ))
                .await
                .unwrap();
        }

        let set = |name: &str| {
            harness
                .client
                .patch("/users/@me")
                .header(Header::new("X-Session-Token", session.token.clone()))
                .json(&json!({ "avatar": format!("{name}-{}", user.id) }))
                .dispatch()
        };

        assert_eq!(set("moving").await.status(), Status::Forbidden);
        assert_eq!(set("still").await.status(), Status::Ok);

        let now = Timestamp::now_utc();
        let granted = harness
            .client
            .put(format!(
                "/internal/users/{}/entitlements/{}",
                user.id,
                v0::EntitlementKey::UpcomingSubscription.id()
            ))
            .header(Header::new(
                "Authorization",
                "Bearer test-entitlements-secret",
            ))
            .json(&json!({
                "expires_at": now + std::time::Duration::from_secs(3600),
                "revision": 1,
                "since": now,
            }))
            .dispatch()
            .await;
        assert_eq!(granted.status(), Status::Ok);
        assert_eq!(set("moving").await.status(), Status::Ok);
    }

    #[rocket::async_test]
    async fn look_needs_premium_and_is_checked() {
        let harness = TestHarness::new().await;
        let (_, session, user) = harness.new_user().await;
        let set = |look: serde_json::Value| {
            harness
                .client
                .patch("/users/@me")
                .header(Header::new("X-Session-Token", session.token.clone()))
                .json(&json!({ "look": look }))
                .dispatch()
        };
        let look = json!({ "colours": ["#ff6b5e", "#5e8bff"], "frame": "dragon", "name": "shine", "font": "pixel", "effect": "christmas", "border": "ocean", "plate": "night" });

        assert_eq!(set(look.clone()).await.status(), Status::Forbidden);

        let now = Timestamp::now_utc();
        harness
            .client
            .put(format!(
                "/internal/users/{}/entitlements/{}",
                user.id,
                v0::EntitlementKey::UpcomingSubscription.id()
            ))
            .header(Header::new(
                "Authorization",
                "Bearer test-entitlements-secret",
            ))
            .json(&json!({
                "expires_at": now + std::time::Duration::from_secs(3600),
                "revision": 1,
                "since": now,
            }))
            .dispatch()
            .await;

        let response = set(look).await;
        assert_eq!(response.status(), Status::Ok);
        let edited: v0::User = response.into_json().await.unwrap();
        assert_eq!(edited.look.unwrap().frame.as_deref(), Some("dragon"));
        assert!(edited.awards.iter().any(|award| award.id == "premium"));
        assert!(edited.awards.iter().any(|award| award.id == "pioneer"));

        for bad in [
            json!({ "frame": "</style>" }),
            json!({ "plate": "unknown" }),
            json!({ "colours": ["red"] }),
            json!({ "colours": ["#000000", "#000000", "#000000"] }),
        ] {
            assert_ne!(set(bad).await.status(), Status::Ok);
        }
    }
}
