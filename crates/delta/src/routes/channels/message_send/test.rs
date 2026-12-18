use std::collections::HashMap;

use crate::{rocket, util::test::TestHarness};
use murphy_database::{
    Channel, Member, Message, MessageFlagsValue, PartialChannel, PartialMember, Role, Server,
    Session,
    util::{idempotency::IdempotencyKey, reference::Reference},
};
use murphy_models::v0::{self, DataCreateServerChannel, MessageFlags};
use murphy_permissions::{ChannelPermission, OverrideField};
use murphy_result::ErrorType;
use rocket::http::{ContentType, Header, Status};
use serde_json::Value;

#[rocket::async_test]
async fn message_mention_constraints() {
    let harness = TestHarness::new().await;
    let (_, _, user) = harness.new_user().await;
    let (_, _, second_user) = harness.new_user().await;

    let (server, channels) = Server::create(
        &harness.db,
        v0::DataCreateServer {
            name: "Test Server".to_string(),
            ..Default::default()
        },
        &user,
        true,
    )
    .await
    .expect("Failed to create test server");

    let server_mut: &mut Server = &mut server.clone();
    let mut locked_channel = Channel::create_server_channel(
        &harness.db,
        server_mut,
        DataCreateServerChannel {
            channel_type: v0::LegacyServerChannelType::Text,
            name: "Hidden Channel".to_string(),
            description: None,
            forum: None,
            nsfw: Some(false),
            voice: None,
        },
        true,
    )
    .await
    .expect("Failed to make new channel");

    let role = Role::create(&harness.db, &server, "Show Hidden Channel".to_string())
        .await
        .expect("Failed to create the role");

    let mut overrides = HashMap::new();
    overrides.insert(
        role.id.clone(),
        OverrideField {
            a: (ChannelPermission::ViewChannel) as i64,
            d: 0,
        },
    );

    let partial = PartialChannel {
        thread: None,
        name: None,
        owner: None,
        description: None,
        icon: None,
        nsfw: None,
        active: None,
        permissions: None,
        role_permissions: Some(overrides),
        default_permissions: Some(OverrideField {
            a: 0,
            d: ChannelPermission::ViewChannel as i64,
        }),
        last_message_id: None,
        voice: None,
        slowmode: None,
    };
    locked_channel
        .update(&harness.db, partial, vec![])
        .await
        .expect("Failed to update the channel permissions for special role");

    Member::create(&harness.db, &server, &user, Some(channels.clone()))
        .await
        .expect("Failed to create member");
    let member = Reference::from_unchecked(&user.id)
        .as_member(&harness.db, &server.id)
        .await
        .expect("Failed to get member");

    // Second user is not part of the server
    let message = Message::create_from_api(
        &harness.db,
        &harness.amqp,
        locked_channel.clone(),
        v0::DataMessageSend {
            content: Some(format!("<@{}>", second_user.id)),
            nonce: None,
            attachments: None,
            replies: None,
            embeds: None,
            masquerade: None,
            interactions: None,
            flags: None,
            auto_ack: false,
        },
        v0::MessageAuthor::User(&user.clone().into(&harness.db, Some(&user)).await),
        Some(user.clone().into(&harness.db, Some(&user)).await),
        Some(member.clone().into()),
        user.limits().await,
        IdempotencyKey::unchecked_from_string("0".to_string()),
        false,
        true,
    )
    .await
    .expect("Failed to create message");

    // The mention should not go through here
    assert!(
        message.mentions.is_none() || message.mentions.unwrap().is_empty(),
        "Mention failed to be scrubbed when the user is not part of the server"
    );

    Member::create(&harness.db, &server, &second_user, Some(channels.clone()))
        .await
        .expect("Failed to create second member");
    let mut second_member = Reference::from_unchecked(&second_user.id)
        .as_member(&harness.db, &server.id)
        .await
        .expect("Failed to get second member");

    // Second user cannot see the channel
    let message = Message::create_from_api(
        &harness.db,
        &harness.amqp,
        locked_channel.clone(),
        v0::DataMessageSend {
            content: Some(format!("<@{}>", second_user.id)),
            nonce: None,
            attachments: None,
            replies: None,
            embeds: None,
            masquerade: None,
            interactions: None,
            flags: None,
            auto_ack: false,
        },
        v0::MessageAuthor::User(&user.clone().into(&harness.db, Some(&user)).await),
        Some(user.clone().into(&harness.db, Some(&user)).await),
        Some(member.clone().into()),
        user.limits().await,
        IdempotencyKey::unchecked_from_string("1".to_string()),
        false,
        true,
    )
    .await
    .expect("Failed to create message");

    // The mention should not go through here
    assert!(
        message.mentions.is_none() || message.mentions.unwrap().is_empty(),
        "Mention failed to be scrubbed when the user cannot see the channel"
    );

    let second_member_roles = vec![role.id.clone()];
    let partial = PartialMember {
        id: None,
        joined_at: None,
        nickname: None,
        pronouns: None,
        avatar: None,
        timeout: None,
        roles: Some(second_member_roles),
        can_publish: None,
        can_receive: None,
    };
    second_member
        .update(&harness.db, partial, vec![])
        .await
        .expect("Failed to update the second user's roles");

    // This time the mention SHOULD go through
    let message = Message::create_from_api(
        &harness.db,
        &harness.amqp,
        locked_channel.clone(),
        v0::DataMessageSend {
            content: Some(format!("<@{}>", second_user.id)),
            nonce: None,
            attachments: None,
            replies: None,
            embeds: None,
            masquerade: None,
            interactions: None,
            flags: None,
            auto_ack: false,
        },
        v0::MessageAuthor::User(&user.clone().into(&harness.db, Some(&user)).await),
        Some(user.clone().into(&harness.db, Some(&user)).await),
        Some(member.clone().into()),
        user.limits().await,
        IdempotencyKey::unchecked_from_string("2".to_string()),
        false,
        true,
    )
    .await
    .expect("Failed to create message");

    // The mention SHOULD go through here
    assert!(
        message.mentions.is_some() && !message.mentions.unwrap().is_empty(),
        "Mention was scrubbed when the user can see the channel"
    );
}

#[rocket::async_test]
async fn message_reply() {
    let harness = TestHarness::new().await;
    let (_, _, user) = harness.new_user().await;
    let (server, channels) = harness.new_server(&user).await;
    let channel = harness.new_channel(&server).await;
    let (_, member, message) = harness.new_message(&user, &server, channels).await;

    // Send a message with a reply
    // Should succeed
    let message_with_reply = Message::create_from_api(
        &harness.db,
        &harness.amqp,
        channel.clone(),
        v0::DataMessageSend {
            content: Some("Message with reply".to_string()),
            nonce: None,
            attachments: None,
            replies: Some(vec![v0::ReplyIntent {
                id: message.id.clone(),
                mention: false,
                fail_if_not_exists: Some(true),
            }]),
            embeds: None,
            masquerade: None,
            interactions: None,
            flags: None,
            auto_ack: false,
        },
        v0::MessageAuthor::User(&user.clone().into(&harness.db, Some(&user)).await),
        Some(user.clone().into(&harness.db, Some(&user)).await),
        Some(member.clone().into()),
        user.limits().await,
        IdempotencyKey::unchecked_from_string("1".to_string()),
        false,
        false,
    )
    .await
    .expect("Failed to create message with reply");

    assert!(
        message_with_reply.replies.is_some(),
        "Message replies is None",
    );

    let replies = message_with_reply.replies.unwrap();

    assert!(!replies.is_empty(), "Message replies is empty",);

    assert_eq!(replies[0], message.id, "Message reply ID does not match",);

    // Delete the message
    message
        .clone()
        .delete(&harness.db)
        .await
        .expect("Failed to delete message");

    // Attempt to create messages with a reply to a deleted message

    // fail_if_not_exists is set to false
    // Should send the message without a reply
    let message_with_missing_reply = Message::create_from_api(
        &harness.db,
        &harness.amqp,
        channel.clone(),
        v0::DataMessageSend {
            content: Some("Message with missing reply".to_string()),
            nonce: None,
            attachments: None,
            replies: Some(vec![v0::ReplyIntent {
                id: message.id.clone(),
                mention: false,
                fail_if_not_exists: Some(false),
            }]),
            embeds: None,
            masquerade: None,
            interactions: None,
            flags: None,
            auto_ack: false,
        },
        v0::MessageAuthor::User(&user.clone().into(&harness.db, Some(&user)).await),
        Some(user.clone().into(&harness.db, Some(&user)).await),
        Some(member.clone().into()),
        user.limits().await,
        IdempotencyKey::unchecked_from_string("3".to_string()),
        false,
        false,
    )
    .await
    .expect("Failed to create message with missing reply");

    assert!(
        message_with_missing_reply.replies.is_none()
            || message_with_missing_reply.replies.unwrap().is_empty(),
        "Message replies exist when they shouldn't",
    );

    // fail_if_not_exists is set to true
    // Should fail to send the message
    Message::create_from_api(
        &harness.db,
        &harness.amqp,
        channel.clone(),
        v0::DataMessageSend {
            content: Some("Message with missing reply".to_string()),
            nonce: None,
            attachments: None,
            replies: Some(vec![v0::ReplyIntent {
                id: message.id.clone(),
                mention: false,
                fail_if_not_exists: Some(true),
            }]),
            embeds: None,
            masquerade: None,
            interactions: None,
            flags: None,
            auto_ack: false,
        },
        v0::MessageAuthor::User(&user.clone().into(&harness.db, Some(&user)).await),
        Some(user.clone().into(&harness.db, Some(&user)).await),
        Some(member.clone().into()),
        user.limits().await,
        IdempotencyKey::unchecked_from_string("4".to_string()),
        false,
        false,
    )
    .await
    .expect_err("Created message with missing reply and true fail");

    // fail_if_not_exists is not set
    // Should fail to send the message
    Message::create_from_api(
        &harness.db,
        &harness.amqp,
        channel.clone(),
        v0::DataMessageSend {
            content: Some("Message with missing reply".to_string()),
            nonce: None,
            attachments: None,
            replies: Some(vec![v0::ReplyIntent {
                id: message.id.clone(),
                mention: false,
                fail_if_not_exists: None,
            }]),
            embeds: None,
            masquerade: None,
            interactions: None,
            flags: None,
            auto_ack: false,
        },
        v0::MessageAuthor::User(&user.clone().into(&harness.db, Some(&user)).await),
        Some(user.clone().into(&harness.db, Some(&user)).await),
        Some(member.clone().into()),
        user.limits().await,
        IdempotencyKey::unchecked_from_string("4".to_string()),
        false,
        false,
    )
    .await
    .expect_err("Created message with missing reply and none fail");
}

#[rocket::async_test]
async fn mass_mentions_test() {
    let harness = TestHarness::new().await;
    let (_, _, user) = harness.new_user().await;
    let (_, _, other_user) = harness.new_user().await;
    let (server, _) = harness.new_server(&user).await;
    let channel = harness.new_channel(&server).await;
    let role = harness
        .new_role(
            &server,
            1,
            Some(OverrideField {
                a: (ChannelPermission::MentionEveryone as i64)
                    | (ChannelPermission::MentionRoles as i64),
                d: 0,
            }),
        )
        .await;
    let (mut other_member, _) = Member::create(&harness.db, &server, &other_user, None)
        .await
        .expect("Failed to add test member");

    // Send a message with an everyone and role mention.
    // Should fail
    let bad_message_with_mentions = Message::create_from_api(
        &harness.db,
        &harness.amqp,
        channel.clone(),
        v0::DataMessageSend {
            content: Some(format!("Mentioning @everyone and role <%{}>", &role.id)),
            nonce: None,
            attachments: None,
            replies: None,
            embeds: None,
            masquerade: None,
            interactions: None,
            flags: None,
            auto_ack: false,
        },
        v0::MessageAuthor::User(
            &other_user
                .clone()
                .into(&harness.db, Some(&other_user))
                .await,
        ),
        Some(
            other_user
                .clone()
                .into(&harness.db, Some(&other_user))
                .await,
        ),
        Some(other_member.clone().into()),
        other_user.limits().await,
        IdempotencyKey::unchecked_from_string("1".to_string()),
        false,
        true,
    )
    .await
    .expect_err("Should not have created message with everyone and role pings");

    assert!(
        matches!(
            bad_message_with_mentions.error_type,
            ErrorType::MissingPermission { .. }
        ),
        "Intentional permissions error did not return MissingPermission"
    );

    // Send a mass mention inside a codeblock.
    // Should be undetected and therefor pass
    let message_with_codeblock = Message::create_from_api(
        &harness.db,
        &harness.amqp,
        channel.clone(),
        v0::DataMessageSend {
            content: Some(format!("Mentioning `@everyone` and role `<%{}>`", &role.id)),
            nonce: None,
            attachments: None,
            replies: None,
            embeds: None,
            masquerade: None,
            interactions: None,
            flags: None,
            auto_ack: false,
        },
        v0::MessageAuthor::User(
            &other_user
                .clone()
                .into(&harness.db, Some(&other_user))
                .await,
        ),
        Some(
            other_user
                .clone()
                .into(&harness.db, Some(&other_user))
                .await,
        ),
        Some(other_member.clone().into()),
        other_user.limits().await,
        IdempotencyKey::unchecked_from_string("1".to_string()),
        false,
        true,
    )
    .await
    .expect("Failed to create message with everyone and role pings in codeblocks");

    assert!(
        message_with_codeblock.flags.is_none()
            || !MessageFlagsValue(message_with_codeblock.flags.unwrap())
                .has(MessageFlags::MentionsEveryone),
        "Message flags mentions everyone when inside codeblock",
    );

    assert!(
        message_with_codeblock.role_mentions.is_none(),
        "Role mentions detected when inside codeblock"
    );

    other_member.roles.push(role.id.clone());
    harness
        .db
        .update_member(
            &other_member.id,
            &PartialMember {
                avatar: None,
                id: None,
                joined_at: None,
                nickname: None,
                pronouns: None,
                roles: Some(vec![role.id.clone()]),
                timeout: None,
                can_publish: None,
                can_receive: None,
            },
            vec![],
        )
        .await
        .expect("Failed to add role to user");

    // Send a message with an everyone and role mention.
    // Should succeed
    let message_with_mentions = Message::create_from_api(
        &harness.db,
        &harness.amqp,
        channel.clone(),
        v0::DataMessageSend {
            content: Some(format!("Mentioning @everyone and role <%{}>", &role.id)),
            nonce: None,
            attachments: None,
            replies: None,
            embeds: None,
            masquerade: None,
            interactions: None,
            flags: None,
            auto_ack: false,
        },
        v0::MessageAuthor::User(
            &other_user
                .clone()
                .into(&harness.db, Some(&other_user))
                .await,
        ),
        Some(
            other_user
                .clone()
                .into(&harness.db, Some(&other_user))
                .await,
        ),
        Some(other_member.clone().into()),
        other_user.limits().await,
        IdempotencyKey::unchecked_from_string("1".to_string()),
        false,
        true,
    )
    .await
    .expect("Failed to create message with everyone and role pings");

    assert!(
        message_with_mentions.flags.is_some(),
        "Message flags is None",
    );

    assert!(
        MessageFlagsValue(message_with_mentions.flags.unwrap())
            .has(MessageFlags::MentionsEveryone),
        "Message flags does not mention everyone. Flag value is {}",
        message_with_mentions.flags.unwrap()
    );

    assert!(
        message_with_mentions.role_mentions.is_some(),
        "Message has no role mentions"
    );
}

async fn send_external_emoji(
    harness: &TestHarness,
    session: &Session,
    channel: &Channel,
    body: Value,
) -> Status {
    harness
        .client
        .post(format!("/channels/{}/messages", channel.id()))
        .header(ContentType::JSON)
        .header(Header::new("x-session-token", session.token.to_string()))
        .body(body.to_string())
        .dispatch()
        .await
        .status()
}

async fn assert_external_emoji_gated(field: &str, body: impl Fn(&str) -> Value) {
    let harness = TestHarness::new().await;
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

    let body = body(&emoji.id);

    assert_eq!(
        send_external_emoji(&harness, &session, &allowed, body.clone()).await,
        Status::Ok,
        "Sending external emoji in {field} failed with UseExternalEmojis"
    );
    assert_eq!(
        send_external_emoji(&harness, &session, &denied, body).await,
        Status::Forbidden,
        "Sent external emoji in {field} without UseExternalEmojis"
    );
}

#[rocket::async_test]
async fn send_content_external_emoji() {
    assert_external_emoji_gated("content", |id| json!({ "content": format!(":{id}:") })).await;
}

#[rocket::async_test]
async fn send_embed_description_external_emoji() {
    assert_external_emoji_gated(
        "embed description",
        |id| json!({ "embeds": [{ "description": format!(":{id}:") }] }),
    )
    .await;
}

#[rocket::async_test]
async fn send_embed_title_external_emoji() {
    assert_external_emoji_gated(
        "embed title",
        |id| json!({ "embeds": [{ "title": format!(":{id}:") }] }),
    )
    .await;
}

#[rocket::async_test]
async fn send_interactions_reactions_external_emoji() {
    assert_external_emoji_gated(
        "interactions.reactions",
        |id| json!({ "content": "react", "interactions": { "reactions": [id] } }),
    )
    .await;
}

#[rocket::async_test]
async fn emoji_from_other_servers_need_premium() {
    let harness = TestHarness::new().await;
    let (_, session, user) = harness.new_user().await;
    let (server, channels) = harness.new_server(&user).await;
    let (other, _) = harness.new_server(&user).await;
    let own = harness.new_emoji(&server, &user).await;
    let foreign = harness.new_emoji(&other, &user).await;

    let send = |emoji: &str| {
        harness
            .client
            .post(format!("/channels/{}/messages", channels[0].id()))
            .header(Header::new("X-Session-Token", session.token.clone()))
            .json(&json!({ "content": format!("hi :{emoji}:") }))
            .dispatch()
    };

    assert_eq!(send(&own.id).await.status(), Status::Ok);
    assert_eq!(send(&foreign.id).await.status(), Status::Forbidden);

    let now = iso8601_timestamp::Timestamp::now_utc();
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
    assert_eq!(send(&foreign.id).await.status(), Status::Ok);
}
