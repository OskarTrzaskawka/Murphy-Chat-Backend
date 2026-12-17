use murphy_database::{
    util::{permissions::DatabasePermissionQuery, reference::Reference},
    Database, User,
};
use murphy_models::v0;
use murphy_permissions::{calculate_server_permissions, ChannelPermission};
use murphy_result::Result;
use rocket::{serde::json::Json, State};

/// # Check the public list
///
/// Says whether a server is in the list, and what it still needs if it isn't.
#[openapi(tag = "Discover")]
#[get("/<server>/discover")]
pub async fn discover_get(
    db: &State<Database>,
    server: Reference<'_>,
    user: User,
) -> Result<Json<v0::ServerListingStatus>> {
    let server = server.as_server(db).await?;
    let mut query = DatabasePermissionQuery::new(db, &user).server(&server);
    calculate_server_permissions(&mut query)
        .await
        .throw_if_lacking_channel_permission(ChannelPermission::ManageServer)?;

    Ok(Json(server.listing_status(db).await?))
}
