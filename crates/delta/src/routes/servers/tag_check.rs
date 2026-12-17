use murphy_database::{
    util::{permissions::DatabasePermissionQuery, reference::Reference},
    Database, User,
};
use murphy_models::v0;
use murphy_permissions::{calculate_server_permissions, ChannelPermission};
use murphy_result::Result;
use rocket::{serde::json::Json, State};

/// # Check tag
///
/// Find out whether a server could have this tag, or whether it is taken.
#[openapi(tag = "Server Information")]
#[get("/<target>/tag/<text>")]
pub async fn check_tag(
    db: &State<Database>,
    user: User,
    target: Reference<'_>,
    text: &str,
) -> Result<Json<v0::TagAvailability>> {
    let server = target.as_server(db).await?;
    let mut query = DatabasePermissionQuery::new(db, &user).server(&server);
    calculate_server_permissions(&mut query)
        .await
        .throw_if_lacking_channel_permission(ChannelPermission::ManageServer)?;

    server.check_tag(db, text).await.map(Json)
}
