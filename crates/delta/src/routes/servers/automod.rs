use murphy_database::{
    util::{permissions::DatabasePermissionQuery, reference::Reference},
    Database, PartialServer, Server, User,
};
use murphy_models::v0;
use murphy_permissions::{calculate_server_permissions, ChannelPermission};
use murphy_result::{create_error, Result};
use rocket::{serde::json::Json, State};
use validator::Validate;

async fn managed_server(db: &Database, user: &User, target: Reference<'_>) -> Result<Server> {
    let server = target.as_server(db).await?;
    let mut query = DatabasePermissionQuery::new(db, user).server(&server);
    calculate_server_permissions(&mut query)
        .await
        .throw_if_lacking_channel_permission(ChannelPermission::ManageServer)?;
    Ok(server)
}

/// # Fetch automatic moderation
///
/// What is kept out of a server automatically. Needs the permission to manage it.
#[openapi(tag = "Server Information")]
#[get("/<target>/automod")]
pub async fn get_automod(
    db: &State<Database>,
    user: User,
    target: Reference<'_>,
) -> Result<Json<v0::ServerAutomod>> {
    let server = managed_server(db, &user, target).await?;
    Ok(Json(server.automod.unwrap_or_default()))
}

/// # Set automatic moderation
///
/// Replaces all of the rules.
#[openapi(tag = "Server Information")]
#[put("/<target>/automod", data = "<data>")]
pub async fn set_automod(
    db: &State<Database>,
    user: User,
    target: Reference<'_>,
    data: Json<v0::ServerAutomod>,
) -> Result<Json<v0::ServerAutomod>> {
    let mut data = data.into_inner();
    data.validate().map_err(|error| {
        create_error!(FailedValidation {
            error: error.to_string()
        })
    })?;
    for list in [&mut data.words, &mut data.allowed_links] {
        list.iter_mut().for_each(|word| *word = word.trim().to_string());
        list.retain(|word| !word.is_empty());
        if list.iter().any(|word| word.len() > 100) {
            return Err(create_error!(InvalidProperty));
        }
    }

    let server = managed_server(db, &user, target).await?;

    // No event, only whoever opens the settings may know the rules
    #[allow(clippy::disallowed_methods)]
    db.update_server(
        &server.id,
        &PartialServer {
            automod: Some(data.clone()),
            ..Default::default()
        },
        vec![],
    )
    .await?;

    Ok(Json(data))
}

#[cfg(test)]
mod test;
