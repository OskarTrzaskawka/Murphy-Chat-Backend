use murphy_database::{
    util::{permissions::DatabasePermissionQuery, reference::Reference},
    Database, DiscoverRequestType, PartialServer, User,
};
use murphy_permissions::{calculate_server_permissions, ChannelPermission, PermissionQuery};
use murphy_result::Result;
use rocket::State;
use rocket_empty::EmptyResponse;

/// # Remove server from the public list
///
/// The Murphy team can also do this to other servers, which then can't come back.
#[openapi(tag = "Discover")]
#[delete("/<server>/discover")]
pub async fn discover_remove(
    db: &State<Database>,
    server: Reference<'_>,
    user: User,
) -> Result<EmptyResponse> {
    let mut server = server.as_server(db).await?;
    let mut query = DatabasePermissionQuery::new(db, &user).server(&server);
    let permissions = calculate_server_permissions(&mut query).await;
    let is_member = query.are_we_a_member().await;

    if user.is_team() && !is_member {
        db.insert_discover_ban(DiscoverRequestType::Server, &server.id)
            .await?;
    } else {
        permissions.throw_if_lacking_channel_permission(ChannelPermission::ManageServer)?;
    }

    server
        .update(
            db,
            PartialServer {
                discoverable: Some(false),
                ..Default::default()
            },
            vec![],
        )
        .await
        .map(|_| EmptyResponse)
}
