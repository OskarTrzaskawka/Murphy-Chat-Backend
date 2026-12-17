use crate::User;

#[test]
fn username_validation_blocked_names() {
    let username_admin = "Admin";
    let username_murphy = "Murphy";
    let username_murphychat = "MurphyChat";
    let username_allowed = "Allowed";

    assert!(User::validate_username(username_admin).is_err());
    assert!(User::validate_username(username_murphy).is_err());
    assert!(User::validate_username(username_murphychat).is_err());
    assert!(User::validate_username(username_allowed).is_ok());
}

#[test]
fn username_validation_blocked_patterns() {
    let username_grave = "```_test";
    let username_discord = "discord.gg_test";
    let username_guilded = "guilded.gg_test";
    let username_murphy = "themurphybot.com_test";
    let username_http = "http://_test";
    let username_https = "https://_test";

    assert!(User::validate_username(username_grave).is_err());
    assert!(User::validate_username(username_discord).is_err());
    assert!(User::validate_username(username_guilded).is_err());
    assert!(User::validate_username(username_murphy).is_err());
    assert!(User::validate_username(username_http).is_err());
    assert!(User::validate_username(username_https).is_err());
}

#[tokio::test]
async fn username_sanitisation_clean() {
    let username_clean = "Test";

    let username_clean_sanitised = User::sanitise_username(username_clean).await;

    assert!(username_clean_sanitised.is_ok());
    assert_eq!(username_clean, username_clean_sanitised.unwrap());
}

#[tokio::test]
async fn username_sanitisation_homoglyphs() {
    let username_homoglyphs = "𝔽𝕌Ňℕｙ";

    let username_homoglyphs_sanitised =
        User::sanitise_username(username_homoglyphs).await.unwrap();

    assert_ne!(username_homoglyphs, username_homoglyphs_sanitised);
    assert_eq!("funny", username_homoglyphs_sanitised);
}

#[tokio::test]
async fn username_sanitisation_padding() {
    let username_padding = "a";

    let username = User::sanitise_username(username_padding).await.unwrap();

    assert_eq!("a_", username);
}

#[test]
fn nobody_can_pretend_to_be_us() {
    for name in [
        "murphy",
        "Murphy Support",
        "murphy.chat",
        "xXmurphyXx",
        "m@urphy",
        "m.u.r_p-h.y",
        "mur1phy",
        "muuurrrphy",
        "rnurphy",
        "mvrphy",
        "murph¥",
        "ｍｕｒｐｈｙ",
        "мurрhу",
        "mur\u{200b}phy",
        "𝓂𝓊𝓇𝓅𝒽𝓎",
        "Admin",
        "s.u.p.p.o.r.t",
    ] {
        assert!(User::looks_official(name), "{name}");
    }

    for name in [
        "neverawake_ghost",
        "smurf",
        "murmur",
        "morphy",
        "supporter",
        "Zażółć",
        "日本語",
        "",
    ] {
        assert!(!User::looks_official(name), "{name}");
    }
}

#[tokio::test]
async fn create_user() {
    use lapin::{ExchangeKind, options::ExchangeDeclareOptions, types::FieldTable};
    use murphy_result::Result;

    database_test!(|db| async move {
        let mut created_clean = User::create(&db, "Test".to_string(), None, None)
            .await
            .unwrap();

        assert_eq!("Test", created_clean.username);

        created_clean
            .update_username(&db, "Test2".to_string())
            .await
            .unwrap();

        assert_eq!("Test2", created_clean.username);

        let created_invalid_result: Result<_> =
            User::create(&db, "murphy.chat".to_string(), None, None).await;

        assert!(created_invalid_result.is_err());

        let mut updated_invalid = User::create(&db, "Test".to_string(), None, None)
            .await
            .unwrap();

        let updated_invalid_update_result = updated_invalid
            .update_username(&db, "http://test".to_string())
            .await;

        assert!(updated_invalid_update_result.is_err());
    });
}

#[tokio::test]
async fn remove_profile_background() {
    use crate::{FieldsUser, File, Metadata, PartialUser, UserProfile};
    use lapin::{ExchangeKind, options::ExchangeDeclareOptions, types::FieldTable};

    database_test!(|db| async move {
        let mut user = User::create(&db, "Test".to_string(), None, None)
            .await
            .unwrap();

        let background = File {
            id: "banner_id".to_string(),
            tag: "banners".to_string(),
            filename: "banner.png".to_string(),
            hash: None,
            uploaded_at: None,
            uploader_id: Some(user.id.clone()),
            used_for: None,
            deleted: None,
            reported: None,
            metadata: Metadata::Image {
                width: 100,
                height: 100,
                thumbhash: None,
                animated: None,
            },
            content_type: "image/png".to_string(),
            size: 1,
            message_id: None,
            user_id: None,
            server_id: None,
            object_id: None,
        };

        user.update(
            &db,
            PartialUser {
                profile: Some(UserProfile {
                    background: Some(background),
                    ..Default::default()
                }),
                ..Default::default()
            },
            vec![],
        )
        .await
        .unwrap();

        assert!(user.profile.as_ref().unwrap().background.is_some());

        // Removing the banner without any other field changes used to
        // send MongoDB an empty $set, which it rejects outright.
        user.update(
            &db,
            PartialUser::default(),
            vec![FieldsUser::ProfileBackground],
        )
        .await
        .unwrap();

        assert!(user.profile.as_ref().unwrap().background.is_none());
    });
}
