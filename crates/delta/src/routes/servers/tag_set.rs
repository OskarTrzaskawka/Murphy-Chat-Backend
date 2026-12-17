use murphy_database::{
    util::{permissions::DatabasePermissionQuery, reference::Reference},
    AuditLogEntryAction, Database, PartialServer, User,
};
use murphy_models::v0;
use murphy_permissions::{calculate_server_permissions, ChannelPermission};
use murphy_result::Result;
use rocket::{serde::json::Json, State};

use crate::util::audit_log_reason::AuditLogReason;

/// # Set tag
///
/// Gives a server with Murphy Premium a short tag, which members can wear next
/// to their name.
#[openapi(tag = "Server Information")]
#[put("/<target>/tag", data = "<data>")]
pub async fn set_tag(
    db: &State<Database>,
    user: User,
    reason: AuditLogReason,
    target: Reference<'_>,
    data: Json<v0::ServerTag>,
) -> Result<Json<v0::Server>> {
    let mut server = target.as_server(db).await?;
    let mut query = DatabasePermissionQuery::new(db, &user).server(&server);
    calculate_server_permissions(&mut query)
        .await
        .throw_if_lacking_channel_permission(ChannelPermission::ManageServer)?;

    let before = server.tag.clone();
    server.set_tag(db, data.into_inner()).await?;

    if before != server.tag {
        AuditLogEntryAction::ServerEdit {
            before: PartialServer {
                tag: before,
                ..Default::default()
            },
            after: PartialServer {
                tag: server.tag.clone(),
                ..Default::default()
            },
        }
        .insert(db, server.id.clone(), reason, user.id, None)
        .await;
    }

    Ok(Json(server.into(db).await))
}

#[cfg(test)]
mod test;
