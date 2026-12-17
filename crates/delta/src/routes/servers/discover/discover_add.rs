use murphy_database::{
    util::{permissions::DatabasePermissionQuery, reference::Reference},
    Database, PartialServer, User,
};
use murphy_models::v0;
use murphy_permissions::{calculate_server_permissions, ChannelPermission};
use murphy_result::{create_error, Result};
use rocket::{serde::json::Json, State};
use validator::Validate;

/// # Add server to the public list
///
/// It appears at once if it meets all requirements. Doing this again changes
/// how it is listed.
#[openapi(tag = "Discover")]
#[put("/<server>/discover", data = "<data>")]
pub async fn discover_add(
    db: &State<Database>,
    server: Reference<'_>,
    user: User,
    data: Json<v0::ServerListing>,
) -> Result<Json<v0::ServerListingStatus>> {
    let mut data = data.into_inner();
    data.validate().map_err(|error| {
        create_error!(FailedValidation {
            error: error.to_string()
        })
    })?;

    data.tags = data
        .tags
        .iter()
        .map(|tag| tag.trim().trim_start_matches('#').to_lowercase())
        .filter(|tag| !tag.is_empty())
        .collect();
    if !data.language.bytes().all(|b| b.is_ascii_lowercase())
        || data
            .tags
            .iter()
            .any(|tag| tag.chars().count() > 20 || tag.chars().any(char::is_control))
    {
        return Err(create_error!(InvalidProperty));
    }

    let mut server = server.as_server(db).await?;
    let mut query = DatabasePermissionQuery::new(db, &user).server(&server);
    calculate_server_permissions(&mut query)
        .await
        .throw_if_lacking_channel_permission(ChannelPermission::ManageServer)?;

    let status = server.listing_status(db).await?;
    if status.banned {
        return Err(create_error!(Banned));
    }
    if !status.qualifies {
        return Err(create_error!(InvalidOperation));
    }

    server
        .update(
            db,
            PartialServer {
                discoverable: Some(true),
                listing: Some(data),
                ..Default::default()
            },
            vec![],
        )
        .await?;

    Ok(Json(v0::ServerListingStatus {
        listed: server.is_listed(),
        ..status
    }))
}
