use murphy_database::{
    util::{permissions::DatabasePermissionQuery, reference::Reference},
    AuditLogEntryAction, Database, PartialServer, User,
};
use murphy_permissions::{calculate_server_permissions, ChannelPermission};
use murphy_result::Result;
use rocket::State;
use rocket_empty::EmptyResponse;

use crate::util::audit_log_reason::AuditLogReason;

/// # Remove tag
///
/// Nobody wears the tag of this server any more.
#[openapi(tag = "Server Information")]
#[delete("/<target>/tag")]
pub async fn remove_tag(
    db: &State<Database>,
    user: User,
    reason: AuditLogReason,
    target: Reference<'_>,
) -> Result<EmptyResponse> {
    let mut server = target.as_server(db).await?;
    let mut query = DatabasePermissionQuery::new(db, &user).server(&server);
    calculate_server_permissions(&mut query)
        .await
        .throw_if_lacking_channel_permission(ChannelPermission::ManageServer)?;

    if let Some(tag) = server.tag.clone() {
        server.remove_tag(db).await?;
        AuditLogEntryAction::ServerEdit {
            before: PartialServer {
                tag: Some(tag),
                ..Default::default()
            },
            after: PartialServer::default(),
        }
        .insert(db, server.id, reason, user.id, None)
        .await;
    }

    Ok(EmptyResponse)
}
