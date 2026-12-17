use murphy_database::{
    util::{permissions::DatabasePermissionQuery, reference::Reference},
    Database, User,
};
use murphy_models::v0;
use murphy_permissions::{calculate_server_permissions, ChannelPermission};
use murphy_result::Result;
use rocket::{serde::json::Json, State};

/// # Set custom address
///
/// Gives a server with Murphy Premium an address of its own, which works as an
/// invite that never expires.
#[openapi(tag = "Server Information")]
#[put("/<target>/address", data = "<data>")]
pub async fn set_address(
    db: &State<Database>,
    user: User,
    target: Reference<'_>,
    data: Json<v0::DataSetServerAddress>,
) -> Result<Json<v0::Server>> {
    let mut server = target.as_server(db).await?;
    let mut query = DatabasePermissionQuery::new(db, &user).server(&server);
    calculate_server_permissions(&mut query)
        .await
        .throw_if_lacking_channel_permission(ChannelPermission::ManageServer)?;

    server.set_address(db, &data.address).await?;
    Ok(Json(server.into(db).await))
}

#[cfg(test)]
mod test;
