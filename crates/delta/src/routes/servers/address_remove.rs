use murphy_database::{
    util::{permissions::DatabasePermissionQuery, reference::Reference},
    Database, FieldsServer, PartialServer, User,
};
use murphy_permissions::{calculate_server_permissions, ChannelPermission};
use murphy_result::Result;
use rocket::State;
use rocket_empty::EmptyResponse;

/// # Remove custom address
///
/// Other servers can use it from then on.
#[openapi(tag = "Server Information")]
#[delete("/<target>/address")]
pub async fn remove_address(
    db: &State<Database>,
    user: User,
    target: Reference<'_>,
) -> Result<EmptyResponse> {
    let mut server = target.as_server(db).await?;
    let mut query = DatabasePermissionQuery::new(db, &user).server(&server);
    calculate_server_permissions(&mut query)
        .await
        .throw_if_lacking_channel_permission(ChannelPermission::ManageServer)?;

    server
        .update(db, PartialServer::default(), vec![FieldsServer::Address])
        .await
        .map(|_| EmptyResponse)
}
