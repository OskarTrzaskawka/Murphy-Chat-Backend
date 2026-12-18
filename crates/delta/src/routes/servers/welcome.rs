use murphy_database::{
    util::{permissions::DatabasePermissionQuery, reference::Reference},
    AuditLogEntryAction, Database, FieldsServer, PartialMember, PartialServer, Role, User,
};
use murphy_models::v0;
use murphy_permissions::{calculate_server_permissions, ChannelPermission};
use murphy_result::{create_error, Result};
use rocket::{serde::json::Json, State};
use validator::Validate;

use crate::util::audit_log_reason::AuditLogReason;

/// Nobody may give themselves a role that has power over others
const POWERS: [ChannelPermission; 15] = [
    ChannelPermission::ManageServer,
    ChannelPermission::ManageChannel,
    ChannelPermission::ManagePermissions,
    ChannelPermission::ManageRole,
    ChannelPermission::ManageCustomisation,
    ChannelPermission::KickMembers,
    ChannelPermission::BanMembers,
    ChannelPermission::TimeoutMembers,
    ChannelPermission::AssignRoles,
    ChannelPermission::ManageNicknames,
    ChannelPermission::RemoveAvatars,
    ChannelPermission::ManageMessages,
    ChannelPermission::ManageWebhooks,
    ChannelPermission::ViewAuditLogs,
    ChannelPermission::MentionEveryone,
];

fn is_harmless(role: &Role) -> bool {
    !role.is_managed()
        && role.automatic.is_none()
        && POWERS
            .iter()
            .all(|power| role.permissions.a as u64 & *power as u64 == 0)
}

/// # Set welcome screen
///
/// What new members see first, and the roles that they can give themselves.
#[openapi(tag = "Server Information")]
#[put("/<target>/welcome", data = "<data>")]
pub async fn set_welcome(
    db: &State<Database>,
    user: User,
    reason: AuditLogReason,
    target: Reference<'_>,
    data: Json<v0::ServerWelcome>,
) -> Result<Json<v0::Server>> {
    let data = data.into_inner();
    data.validate().map_err(|error| {
        create_error!(FailedValidation {
            error: error.to_string()
        })
    })?;

    let mut server = target.as_server(db).await?;
    let mut query = DatabasePermissionQuery::new(db, &user).server(&server);
    let permissions = calculate_server_permissions(&mut query).await;
    permissions.throw_if_lacking_channel_permission(ChannelPermission::ManageServer)?;
    if !data.roles.is_empty() {
        permissions.throw_if_lacking_channel_permission(ChannelPermission::AssignRoles)?;
    }

    if data
        .channels
        .iter()
        .any(|item| !server.channels.contains(&item.id))
    {
        return Err(create_error!(UnknownChannel));
    }

    let ranking = query.get_member_rank().unwrap_or(i64::MIN);
    let known = server
        .welcome
        .as_ref()
        .map(|welcome| welcome.roles.as_slice())
        .unwrap_or_default();
    for item in &data.roles {
        let role = server
            .roles
            .get(&item.id)
            .ok_or_else(|| create_error!(InvalidRole))?;
        if !is_harmless(role) {
            return Err(create_error!(InvalidRole));
        }
        // somebody with a higher role may have added it before
        if role.rank <= ranking && !known.iter().any(|known| known.id == item.id) {
            return Err(create_error!(NotElevated));
        }
    }

    let partial = PartialServer {
        welcome: Some(data),
        ..Default::default()
    };
    let before = server.generate_diff(&partial, &[]);
    server.update(db, partial.clone(), vec![]).await?;
    AuditLogEntryAction::ServerEdit {
        before,
        after: partial,
    }
    .insert(db, server.id.clone(), reason, user.id, None)
    .await;

    Ok(Json(server.into(db).await))
}

/// # Remove welcome screen
#[openapi(tag = "Server Information")]
#[delete("/<target>/welcome")]
pub async fn remove_welcome(
    db: &State<Database>,
    user: User,
    reason: AuditLogReason,
    target: Reference<'_>,
) -> Result<Json<v0::Server>> {
    let mut server = target.as_server(db).await?;
    let mut query = DatabasePermissionQuery::new(db, &user).server(&server);
    calculate_server_permissions(&mut query)
        .await
        .throw_if_lacking_channel_permission(ChannelPermission::ManageServer)?;

    let remove = vec![FieldsServer::Welcome];
    let before = server.generate_diff(&PartialServer::default(), &remove);
    server.update(db, PartialServer::default(), remove).await?;
    AuditLogEntryAction::ServerEdit {
        before,
        after: PartialServer::default(),
    }
    .insert(db, server.id.clone(), reason, user.id, None)
    .await;

    Ok(Json(server.into(db).await))
}

async fn change_own_role(
    db: &Database,
    user: &User,
    target: Reference<'_>,
    role_id: &str,
    wanted: bool,
) -> Result<Json<v0::Member>> {
    let server = target.as_server(db).await?;
    #[allow(clippy::disallowed_methods)]
    let mut member = db.fetch_member(&server.id, &user.id).await?;

    let offered = server
        .welcome
        .as_ref()
        .is_some_and(|welcome| welcome.roles.iter().any(|item| item.id == role_id));
    // it may have been given powers after it was put there
    let role = server.roles.get(role_id).filter(|role| is_harmless(role));
    if !offered || role.is_none() {
        return Err(create_error!(InvalidRole));
    }

    if member.roles.iter().any(|id| id == role_id) != wanted {
        let mut roles = member.roles.clone();
        if wanted {
            roles.push(role_id.to_string());
        } else {
            roles.retain(|id| id != role_id);
        }
        member
            .update(
                db,
                PartialMember {
                    roles: Some(roles),
                    ..Default::default()
                },
                vec![],
            )
            .await?;
    }

    Ok(Json(member.into()))
}

/// # Choose a role
///
/// Gives you a role from the welcome screen of the server.
#[openapi(tag = "Server Members")]
#[put("/<target>/welcome/roles/<role_id>")]
pub async fn choose_role(
    db: &State<Database>,
    user: User,
    target: Reference<'_>,
    role_id: String,
) -> Result<Json<v0::Member>> {
    change_own_role(db, &user, target, &role_id, true).await
}

/// # Leave a role
///
/// Takes a role from the welcome screen of the server away from you.
#[openapi(tag = "Server Members")]
#[delete("/<target>/welcome/roles/<role_id>")]
pub async fn leave_role(
    db: &State<Database>,
    user: User,
    target: Reference<'_>,
    role_id: String,
) -> Result<Json<v0::Member>> {
    change_own_role(db, &user, target, &role_id, false).await
}

#[cfg(test)]
mod test;
