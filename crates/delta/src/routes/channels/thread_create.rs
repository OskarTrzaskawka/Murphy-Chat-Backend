use murphy_database::{
    util::{permissions::DatabasePermissionQuery, reference::Reference},
    Channel, Database, User,
};
use murphy_models::v0;
use murphy_permissions::{calculate_channel_permissions, ChannelPermission, PermissionQuery};
use murphy_result::{create_error, Result};
use rocket::{serde::json::Json, State};
use validator::Validate;

use crate::util::automod;

/// # Start a thread
///
/// Starts a thread in a channel of a server, or a post if the channel is a forum.
#[openapi(tag = "Channel Information")]
#[post("/<target>/threads", data = "<data>")]
pub async fn create_thread(
    db: &State<Database>,
    user: User,
    target: Reference<'_>,
    data: Json<v0::DataCreateThread>,
) -> Result<Json<v0::Channel>> {
    let data = data.into_inner();
    data.validate().map_err(|error| {
        create_error!(FailedValidation {
            error: error.to_string()
        })
    })?;

    let channel = target.as_channel(db).await?;
    let mut query = DatabasePermissionQuery::new(db, &user).channel(&channel);
    let permissions = calculate_channel_permissions(&mut query).await;
    permissions.throw_if_lacking_channel_permission(ChannelPermission::SendMessage)?;
    query.are_we_a_member().await;

    if let Some(server) = query.server_ref() {
        automod::check_message(
            db,
            server,
            channel.id(),
            &user,
            query.member_ref().as_deref(),
            &permissions,
            Some(&data.name),
            &[],
            true,
        )
        .await?;
    }

    if let Some(message) = &data.message {
        if db.fetch_message(message).await?.channel != channel.id() {
            return Err(create_error!(NotFound));
        }

        // there is one thread about each message
        let threads = db.fetch_threads(channel.id()).await?;
        if let Some(thread) = threads.into_iter().find(|other| {
            other
                .thread()
                .is_some_and(|thread| thread.message.as_ref() == Some(message))
        }) {
            return Ok(Json(thread.into()));
        }
    }

    channel
        .create_thread(db, &user.id, data.name, data.message)
        .await
        .map(|thread: Channel| Json(thread.into()))
}

#[cfg(test)]
mod test;
