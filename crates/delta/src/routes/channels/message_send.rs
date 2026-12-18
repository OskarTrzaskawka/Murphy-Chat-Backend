use std::time::Duration;

use redis_kiss::{AsyncCommands, get_connection, redis};
use murphy_database::events::client::EventV1;
use murphy_database::util::permissions::DatabasePermissionQuery;
use murphy_database::{AMQP, Channel, Interactions, Message};
use murphy_database::{
    Database, User, UserStat, util::idempotency::IdempotencyKey, util::reference::Reference,
};
use murphy_models::v0;
use murphy_models::v0::ChannelSlowmode;
use murphy_permissions::PermissionQuery;
use murphy_permissions::{ChannelPermission, calculate_channel_permissions};
use murphy_result::{Result, create_error};
use rocket::State;
use rocket::serde::json::Json;
use validator::Validate;

use crate::util::automod;

/// # Send Message
///
/// Sends a message to the given channel.
#[openapi(tag = "Messaging")]
#[post("/<target>/messages", data = "<data>")]
pub async fn message_send(
    db: &State<Database>,
    amqp: &State<AMQP>,
    user: User,
    target: Reference<'_>,
    data: Json<v0::DataMessageSend>,
    idempotency: IdempotencyKey,
) -> Result<Json<v0::Message>> {
    let channel = target.as_channel(db).await?;
    send(db, amqp, user, channel, data.into_inner(), idempotency)
        .await
        .map(Json)
}

/// Check that somebody may send a message and send it
pub async fn send(
    db: &Database,
    amqp: &AMQP,
    user: User,
    channel: Channel,
    data: v0::DataMessageSend,
    idempotency: IdempotencyKey,
) -> Result<v0::Message> {
    data.validate().map_err(|error| {
        create_error!(FailedValidation {
            error: error.to_string()
        })
    })?;

    // Ensure we have permissions to send a message
    let mut query = DatabasePermissionQuery::new(db, &user).channel(&channel);
    let permissions = calculate_channel_permissions(&mut query).await;
    permissions.throw_if_lacking_channel_permission(ChannelPermission::SendMessage)?;

    // Only staff can write in a closed thread
    if channel
        .thread()
        .is_some_and(|thread| thread.closed_by.is_some())
    {
        permissions.throw_if_lacking_channel_permission(ChannelPermission::ManageChannel)?;
    }

    // Verify permissions for masquerade
    if let Some(masq) = &data.masquerade {
        permissions.throw_if_lacking_channel_permission(ChannelPermission::Masquerade)?;

        if masq.colour.is_some() {
            permissions.throw_if_lacking_channel_permission(ChannelPermission::ManageRole)?;
        }
    }

    // Check permissions for embeds
    if data.embeds.as_ref().is_some_and(|v| !v.is_empty()) {
        permissions.throw_if_lacking_channel_permission(ChannelPermission::SendEmbeds)?;
    }

    let user_is_person = user.bot.is_none();

    // Emoji from other servers
    let emoji_ids: Vec<String> = Message::collect_emojis(
        data.content.as_deref(),
        data.embeds.as_deref().unwrap_or_default(),
    )
    .into_iter()
    .collect();
    Message::check_foreign_emojis(db, channel.server(), &user, &emoji_ids).await?;

    // Check permissions for files
    if data.attachments.as_ref().is_some_and(|v| !v.is_empty()) {
        permissions.throw_if_lacking_channel_permission(ChannelPermission::UploadFiles)?;
    }

    // Make sure we have server member (edge case if server owner)
    query.are_we_a_member().await;

    if let Some(server) = query.server_ref() {
        automod::check_message(
            db,
            server,
            channel.id(),
            &user,
            query.member_ref().as_deref(),
            &permissions,
            data.content.as_deref(),
            data.embeds.as_deref().unwrap_or_default(),
            true,
        )
        .await?;
    }

    if !permissions.has_channel_permission(ChannelPermission::BypassSlowmode) {
        if let Channel::TextChannel {
            slowmode: Some(channel_slowmode),
            id: channel_id,
            ..
        } = &channel
        {
            if *channel_slowmode > 0 {
                if let Ok(conn) = get_connection().await {
                    let mut conn = conn.into_inner();

                    let slowmode_key = format!("slowmode:{}:{}", user.id, channel_id);

                    // Atomic check-and-set: only set if absent and apply expiry in one command.
                    let set_result: Option<String> = conn
                        .set_options(
                            &slowmode_key,
                            "1", // The value doesn't matter, only the key's existence
                            redis::SetOptions::default()
                                .conditional_set(redis::ExistenceCheck::NX)
                                .with_expiration(redis::SetExpiry::EX(*channel_slowmode as usize)),
                        )
                        .await
                        .unwrap_or(None);

                    if set_result.is_some() {
                        let idx_key = format!("slowmode_idx:{}", user.id);
                        conn.sadd::<_, _, ()>(&idx_key, channel_id.as_str())
                            .await
                            .ok();
                        conn.expire::<_, ()>(&idx_key, *channel_slowmode as usize)
                            .await
                            .ok();
                    }

                    // If `set_result` is None, the `NX` condition failed because the key already exists.
                    // This means the user is currently in slowmode.
                    if set_result.is_none() {
                        // Fetch the remaining TTL to accurately populate the retry_after field
                        let ttl: i64 = conn.ttl(&slowmode_key).await.unwrap_or(0);

                        // Redis returns positive integers for valid TTLs
                        if ttl > 0 {
                            EventV1::UserSlowmodes {
                                slowmodes: vec![ChannelSlowmode {
                                    channel_id: channel_id.to_string(),
                                    duration: *channel_slowmode,
                                    retry_after: ttl as u64,
                                }],
                            }
                            .p(user.id.clone())
                            .await;
                            return Err(create_error!(InSlowmode {
                                retry_after: ttl as u64
                            }));
                        }
                    } else {
                        EventV1::UserSlowmodes {
                            slowmodes: vec![ChannelSlowmode {
                                channel_id: channel_id.to_string(),
                                duration: *channel_slowmode,
                                retry_after: *channel_slowmode,
                            }],
                        }
                        .p(user.id.clone())
                        .await;
                    }
                }
                // If Redis connection fails, just skip the slowmode check
            }
        }
    }

    // Ensure interactions information is correct
    if let Some(interactions) = &data.interactions {
        let interactions: Interactions = interactions.clone().into();
        interactions.validate(db, &channel, &permissions).await?;
    }

    // Disallow mentions for new users (TRUST-0: <12 hours age) in public servers
    let allow_mentions = if let Some(server) = query.server_ref() {
        if server.discoverable {
            (ulid::Ulid::from_string(&user.id)
                .unwrap()
                .datetime()
                .elapsed()
                .expect("Time went backwards"))
                >= Duration::from_hours(12)
        } else {
            true
        }
    } else {
        true
    };

    // Create the message
    let author: v0::User = user.clone().into(db, Some(&user)).await;

    // Create model user / members
    let model_user = user
        .clone()
        .into_known_static(murphy_presence::is_online(&user.id).await)
        .await;

    let model_member: Option<v0::Member> = query
        .member_ref()
        .as_ref()
        .map(|member| member.clone().into_owned().into());

    let limits = user.limits_in(query.server_ref().as_deref()).await;

    let auto_ack = data.auto_ack;
    let channel_id = channel.id().to_string();

    let message = Message::create_from_api(
        db,
        amqp,
        channel,
        data,
        v0::MessageAuthor::User(&author),
        Some(model_user.clone()),
        model_member.clone(),
        limits,
        idempotency,
        permissions.has_channel_permission(ChannelPermission::SendEmbeds),
        allow_mentions,
    )
    .await?;

    if auto_ack {
        _ = amqp
            .ack_notification_message(user.id, channel_id, message.id.clone())
            .await;
    }

    // For the badge, nothing depends on it
    if user_is_person {
        db.add_user_stat(&message.author, UserStat::Messages, 1)
            .await
            .ok();
    }

    Ok(message.into_model(Some(model_user), model_member))
}

#[cfg(test)]
mod test;
