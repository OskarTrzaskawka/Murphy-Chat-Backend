use murphy_database::{
    util::{permissions::DatabasePermissionQuery, reference::Reference},
    Database, ScheduledMessage, User,
};
use murphy_models::v0;
use murphy_permissions::{calculate_channel_permissions, ChannelPermission, PermissionQuery};
use murphy_result::{create_error, Result};
use rocket::{serde::json::Json, State};
use ulid::Ulid;
use validator::Validate;

use crate::util::planned::now;

/// Most messages that somebody can have waiting
const MAX_WAITING: usize = 50;
const LONGEST_WAIT: i64 = 90 * 24 * 60 * 60 * 1000;

/// # Send a message later
///
/// Everything is checked again when it is sent.
#[openapi(tag = "Messaging")]
#[post("/<target>/schedule", data = "<data>")]
pub async fn schedule(
    db: &State<Database>,
    user: User,
    target: Reference<'_>,
    data: Json<v0::DataScheduleMessage>,
) -> Result<Json<v0::ScheduledMessage>> {
    let data = data.into_inner();
    data.validate().map_err(|error| {
        create_error!(FailedValidation {
            error: error.to_string()
        })
    })?;
    if user.bot.is_some() {
        return Err(create_error!(IsBot));
    }

    let channel = target.as_channel(db).await?;
    let mut query = DatabasePermissionQuery::new(db, &user).channel(&channel);
    calculate_channel_permissions(&mut query)
        .await
        .throw_if_lacking_channel_permission(ChannelPermission::SendMessage)?;
    query.set_server_from_channel().await;

    let limits = user.limits_in(query.server_ref().as_deref()).await;
    if channel.is_forum() || data.content.chars().count() > limits.message_length {
        return Err(create_error!(PayloadTooLarge));
    }
    if data.at <= now() || data.at > now() + LONGEST_WAIT || data.replies.len() > 5 {
        return Err(create_error!(InvalidProperty));
    }
    if db.fetch_scheduled(&user.id).await?.len() >= MAX_WAITING {
        return Err(create_error!(InvalidOperation));
    }

    let message = ScheduledMessage {
        id: Ulid::new().to_string(),
        user: user.id,
        channel: channel.id().to_string(),
        content: data.content,
        replies: data.replies,
        at: data.at,
        error: None,
    }
    .seal()
    .await?;
    db.insert_scheduled(&message).await?;
    Ok(Json(message.into_model().await))
}
