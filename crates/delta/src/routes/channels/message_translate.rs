use murphy_database::{
    util::{permissions::DatabasePermissionQuery, reference::Reference},
    Database, User,
};
use murphy_models::v0;
use murphy_permissions::{calculate_channel_permissions, ChannelPermission};
use murphy_result::Result;
use rocket::{serde::json::Json, State};

use crate::util::translate::translate;

/// # Translate a message
///
/// This happens on our own server, the text isn't given to anybody else.
#[openapi(tag = "Messaging")]
#[post("/<target>/messages/<msg>/translate", data = "<data>")]
pub async fn translate_message(
    db: &State<Database>,
    user: User,
    target: Reference<'_>,
    msg: Reference<'_>,
    data: Json<v0::DataTranslate>,
) -> Result<Json<v0::TranslatedMessage>> {
    let channel = target.as_channel(db).await?;
    let mut query = DatabasePermissionQuery::new(db, &user).channel(&channel);
    let permissions = calculate_channel_permissions(&mut query).await;
    permissions.throw_if_lacking_channel_permission(ChannelPermission::ViewChannel)?;
    permissions.throw_if_lacking_channel_permission(ChannelPermission::ReadMessageHistory)?;

    let message = msg.as_message_in_channel(db, channel.id()).await?;
    translate(message.content.as_deref().unwrap_or_default(), &data.to)
        .await
        .map(Json)
}
