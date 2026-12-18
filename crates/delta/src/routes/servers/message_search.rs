use murphy_database::{
    util::{permissions::DatabasePermissionQuery, reference::Reference},
    Database, Message, MessageFilter, MessageQuery, MessageTimePeriod, User,
};
use murphy_models::v0;
use murphy_permissions::{calculate_channel_permissions, ChannelPermission};
use murphy_result::{create_error, Result};
use rocket::{serde::json::Json, State};
use validator::Validate;

/// # Search a server
///
/// Searches for messages in all channels of a server that you can read.
#[openapi(tag = "Messaging")]
#[post("/<target>/search", data = "<options>")]
pub async fn search(
    db: &State<Database>,
    user: User,
    target: Reference<'_>,
    options: Json<v0::DataMessageSearch>,
) -> Result<Json<v0::BulkMessageResponse>> {
    if user.bot.is_some() {
        return Err(create_error!(IsBot));
    }

    let options = options.into_inner();
    options.validate().map_err(|error| {
        create_error!(FailedValidation {
            error: error.to_string()
        })
    })?;

    let server = target.as_server(db).await?;
    let mut channels = vec![];
    for channel in db.fetch_channels(&server.channels).await? {
        let mut query = DatabasePermissionQuery::new(db, &user)
            .channel(&channel)
            .server(&server);
        let permissions = calculate_channel_permissions(&mut query).await;
        if permissions.has_channel_permission(ChannelPermission::ViewChannel)
            && permissions.has_channel_permission(ChannelPermission::ReadMessageHistory)
        {
            channels.push(channel.id().to_string());
        }
    }

    Message::fetch_with_users(
        db,
        MessageQuery {
            filter: MessageFilter {
                channels: Some(channels),
                query: options.query,
                pinned: options.pinned,
                author: options.author,
                has: options.has,
                ..Default::default()
            },
            time_period: MessageTimePeriod::Absolute {
                before: options.before,
                after: options.after,
                sort: Some(options.sort),
            },
            limit: options.limit,
        },
        &user,
        options.include_users,
        Some(&server.id),
    )
    .await
    .map(Json)
}
