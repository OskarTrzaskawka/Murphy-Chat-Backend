use iso8601_timestamp::Timestamp;
use murphy_database::{
    AuditLogEntryAction, Database, File, Message, PartialMessage, User, tasks,
    util::{permissions::DatabasePermissionQuery, reference::Reference},
};
use murphy_models::v0::{self, Embed};
use murphy_permissions::{ChannelPermission, calculate_channel_permissions};
use murphy_result::{Result, create_error};
use rocket::{State, serde::json::Json};
use validator::Validate;

use crate::util::automod;

/// # Edit Message
///
/// Edits a message that you've previously sent.
#[openapi(tag = "Messaging")]
#[patch("/<target>/messages/<msg>", data = "<edit>")]
pub async fn edit(
    db: &State<Database>,
    user: User,
    target: Reference<'_>,
    msg: Reference<'_>,
    edit: Json<v0::DataEditMessage>,
) -> Result<Json<v0::Message>> {
    let edit = edit.into_inner();
    edit.validate().map_err(|error| {
        create_error!(FailedValidation {
            error: error.to_string()
        })
    })?;

    let channel = target.as_channel(db).await?;

    Message::validate_sum(
        &edit.content,
        edit.embeds.as_deref().unwrap_or_default(),
        user.limits_in_channel(db, &channel).await.message_length,
    )?;

    // Ensure we have permissions to send a message
    let mut query = DatabasePermissionQuery::new(db, &user).channel(&channel);
    let permissions = calculate_channel_permissions(&mut query).await;

    permissions.throw_if_lacking_channel_permission(ChannelPermission::SendMessage)?;

    // Validate external emoji usage
    let emoji_ids: Vec<String> = Message::collect_emojis(
        edit.content.as_deref(),
        edit.embeds.as_deref().unwrap_or_default(),
    )
    .into_iter()
    .collect();
    Message::validate_external_emojis(db, &channel, &permissions, &emoji_ids).await?;
    Message::check_foreign_emojis(db, channel.server(), &user, &emoji_ids).await?;

    let mut message = msg.as_message_in_channel(db, channel.id()).await?;
    if message.author != user.id {
        return Err(create_error!(CannotEditMessage));
    }

    if let Some(server) = query.server_ref() {
        automod::check_message(
            db,
            server,
            channel.id(),
            &user,
            query.member_ref().as_deref(),
            &permissions,
            edit.content.as_deref(),
            edit.embeds.as_deref().unwrap_or_default(),
            false,
        )
        .await?;
    }

    let before = message.content.clone().unwrap_or_default();
    message.edited = Some(Timestamp::now_utc());
    let mut partial = PartialMessage {
        edited: message.edited,
        ..Default::default()
    };

    // 1. Handle content update
    if let Some(content) = &edit.content {
        partial.content = Some(content.clone());
    }

    // 2. Clear any auto generated embeds
    let mut new_embeds: Vec<Embed> = vec![];
    if let Some(embeds) = &message.embeds {
        for embed in embeds {
            if let Embed::Text(embed) = embed {
                new_embeds.push(Embed::Text(embed.clone()))
            }
        }
    }

    // 3. Replace if we are given new embeds
    if let Some(embeds) = edit.embeds {
        // Ensure we have permissions to send embeds
        permissions.throw_if_lacking_channel_permission(ChannelPermission::SendEmbeds)?;

        new_embeds.clear();

        for embed in embeds {
            new_embeds.push(message.create_embed(db, embed).await?);
        }
    }

    partial.embeds = Some(new_embeds);

    // 4. Keep, add and remove attachments
    let mut removed = vec![];
    if let Some(ids) = edit.attachments {
        let mut old = message.attachments.clone().unwrap_or_default();
        let max = user
            .limits_in_channel(db, &channel)
            .await
            .message_attachments;
        if ids.len() > max {
            return Err(create_error!(TooManyAttachments { max }));
        }
        if ids.iter().any(|id| old.iter().all(|file| &file.id != id)) {
            permissions.throw_if_lacking_channel_permission(ChannelPermission::UploadFiles)?;
        }

        let text = partial.content.as_ref().or(message.content.as_ref());
        if ids.is_empty()
            && text.is_none_or(|text| text.is_empty())
            && partial.embeds.as_ref().is_none_or(|embeds| embeds.is_empty())
        {
            return Err(create_error!(EmptyMessage));
        }

        let mut files = vec![];
        for id in &ids {
            match old.iter().position(|file| &file.id == id) {
                Some(index) => files.push(old.remove(index)),
                None => files.push(File::use_attachment(db, id, &message.id, &user.id).await?),
            }
        }
        removed = old.into_iter().map(|file| file.id).collect();
        partial.attachments = Some(files);
    }

    message.update(db, partial, vec![]).await?;

    if !removed.is_empty() {
        db.mark_attachments_as_deleted(&removed).await?;
    }

    // bots change their own messages all the time, that would fill the log
    if let (Some(server), Some(after), None) = (channel.server(), &edit.content, &user.bot) {
        if *after != before {
            AuditLogEntryAction::MessageEdit {
                message: message.id.clone(),
                author: user.id.clone(),
                channel: message.channel.clone(),
                before: Some(before).filter(|text| !text.is_empty()),
                after: Some(after.clone()).filter(|text| !text.is_empty()),
            }
            .insert(
                db,
                server.to_string(),
                None,
                user.id.clone(),
                Some(user.id.clone()),
            )
            .await;
        }
    }

    // Queue up a task for processing embeds if the we have sufficient permissions
    if permissions.has_channel_permission(ChannelPermission::SendEmbeds) {
        if let Some(content) = edit.content {
            tasks::process_embeds::queue(
                message.channel.to_string(),
                message.id.to_string(),
                content,
            )
            .await;
        }
    }

    Ok(Json(message.into_model(None, None)))
}

#[cfg(test)]
mod test {
    use crate::{rocket, util::test::TestHarness};
    use iso8601_timestamp::Timestamp;
    use murphy_database::{
        Channel, Emoji, FileHash, Member, Metadata, PartialChannel, Session, User,
    };
    use murphy_models::v0;
    use murphy_permissions::{ChannelPermission, OverrideField};
    use rocket::http::{ContentType, Header, Status};
    use serde_json::Value;

    async fn emoji_server_setup(harness: &TestHarness) -> (Session, Channel, Channel, Emoji) {
        let (_, _, owner) = harness.new_user().await;
        let (server, channels) = harness.new_server(&owner).await;
        let (other_server, _) = harness.new_server(&owner).await;
        let emoji = harness.new_emoji(&other_server, &owner).await;

        let (_, session, user) = harness.new_user().await;
        harness.give_premium(&user).await;
        Member::create(&harness.db, &server, &user, Some(channels))
            .await
            .expect("Failed to create member");

        let allowed = harness.new_channel(&server).await;
        let mut denied = harness.new_channel(&server).await;
        denied
            .update(
                &harness.db,
                PartialChannel {
                    default_permissions: Some(OverrideField {
                        a: 0,
                        d: ChannelPermission::UseExternalEmojis as i64,
                    }),
                    ..Default::default()
                },
                vec![],
            )
            .await
            .expect("Failed to deny UseExternalEmojis");

        (session, allowed, denied, emoji)
    }

    async fn upload(harness: &TestHarness, user: &User) -> String {
        let id = TestHarness::rand_string();
        let hash = FileHash {
            id: id.clone(),
            processed_hash: id.clone(),
            created_at: Timestamp::now_utc(),
            bucket_id: "bucket".into(),
            path: id.clone(),
            iv: "".into(),
            metadata: Metadata::File,
            content_type: "text/plain".into(),
            size: 1,
        };
        harness.db.insert_attachment_hash(&hash).await.unwrap();
        harness
            .db
            .insert_attachment(&hash.into_file(
                id.clone(),
                "attachments".into(),
                "a.txt".into(),
                user.id.clone(),
            ))
            .await
            .unwrap();
        id
    }

    #[rocket::async_test]
    async fn edit_attachments() {
        let harness = TestHarness::new().await;
        let (_, session, user) = harness.new_user().await;
        let (server, _) = harness.new_server(&user).await;
        let channel = harness.new_channel(&server).await;
        let token = || Header::new("x-session-token", session.token.to_string());

        let (first, second) = (
            upload(&harness, &user).await,
            upload(&harness, &user).await,
        );
        let message: v0::Message = harness
            .client
            .post(format!("/channels/{}/messages", channel.id()))
            .header(token())
            .json(&json!({ "attachments": [first, second] }))
            .dispatch()
            .await
            .into_json()
            .await
            .expect("`Message`");

        let set = |ids: Vec<String>| {
            harness
                .client
                .patch(format!(
                    "/channels/{}/messages/{}",
                    channel.id(),
                    message.id
                ))
                .header(token())
                .json(&json!({ "attachments": ids }))
                .dispatch()
        };

        // one stays, one goes, one is new
        let third = upload(&harness, &user).await;
        let response = set(vec![second.clone(), third.clone()]).await;
        assert_eq!(response.status(), Status::Ok);
        let edited: v0::Message = response.into_json().await.unwrap();
        assert_eq!(
            edited
                .attachments
                .unwrap()
                .iter()
                .map(|file| file.id.clone())
                .collect::<Vec<_>>(),
            [second.clone(), third]
        );
        assert_eq!(
            harness
                .db
                .fetch_attachment("attachments", &first)
                .await
                .unwrap()
                .deleted,
            Some(true)
        );

        // a file that was used already, and an empty message
        assert_ne!(set(vec![first]).await.status(), Status::Ok);
        assert_ne!(set(vec![]).await.status(), Status::Ok);
        assert_eq!(set(vec![second]).await.status(), Status::Ok);
    }

    async fn send_plain(
        harness: &TestHarness,
        session: &Session,
        channel: &Channel,
    ) -> v0::Message {
        let response = harness
            .client
            .post(format!("/channels/{}/messages", channel.id()))
            .header(ContentType::JSON)
            .header(Header::new("x-session-token", session.token.to_string()))
            .body(json!({ "content": "hello" }).to_string())
            .dispatch()
            .await;

        assert_eq!(response.status(), Status::Ok);
        response.into_json().await.expect("`Message`")
    }

    async fn edit(
        harness: &TestHarness,
        session: &Session,
        channel: &Channel,
        body: Value,
    ) -> Status {
        let message = send_plain(harness, session, channel).await;

        harness
            .client
            .patch(format!(
                "/channels/{}/messages/{}",
                channel.id(),
                message.id
            ))
            .header(ContentType::JSON)
            .header(Header::new("x-session-token", session.token.to_string()))
            .body(body.to_string())
            .dispatch()
            .await
            .status()
    }

    #[rocket::async_test]
    async fn edit_content_external_emoji() {
        let harness = TestHarness::new().await;
        let (session, allowed, denied, emoji) = emoji_server_setup(&harness).await;
        let body = json!({ "content": format!(":{}:", emoji.id) });

        assert_eq!(
            edit(&harness, &session, &allowed, body.clone()).await,
            Status::Ok
        );
        assert_eq!(
            edit(&harness, &session, &denied, body).await,
            Status::Forbidden,
            "External emoji was edited into content without UseExternalEmojis"
        );
    }

    #[rocket::async_test]
    async fn edit_embed_description_external_emoji() {
        let harness = TestHarness::new().await;
        let (session, allowed, denied, emoji) = emoji_server_setup(&harness).await;
        let body = json!({ "embeds": [{ "description": format!(":{}:", emoji.id) }] });

        assert_eq!(
            edit(&harness, &session, &allowed, body.clone()).await,
            Status::Ok
        );
        assert_eq!(
            edit(&harness, &session, &denied, body).await,
            Status::Forbidden,
            "External emoji was edited into embed description without UseExternalEmojis"
        );
    }

    #[rocket::async_test]
    async fn edit_embed_title_external_emoji() {
        let harness = TestHarness::new().await;
        let (session, allowed, denied, emoji) = emoji_server_setup(&harness).await;
        let body = json!({ "embeds": [{ "title": format!(":{}:", emoji.id) }] });

        assert_eq!(
            edit(&harness, &session, &allowed, body.clone()).await,
            Status::Ok
        );
        assert_eq!(
            edit(&harness, &session, &denied, body).await,
            Status::Forbidden,
            "External emoji was edited into embed title without UseExternalEmojis"
        );
    }
}
