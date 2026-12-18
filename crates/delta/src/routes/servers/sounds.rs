use murphy_database::{
    util::{permissions::DatabasePermissionQuery, reference::Reference},
    Database, File, PartialServer, Server, User,
};
use murphy_models::v0;
use murphy_permissions::{calculate_server_permissions, ChannelPermission};
use murphy_result::{create_error, Result};
use rocket::{serde::json::Json, State};
use ulid::Ulid;
use validator::Validate;

/// Most sounds that a server can have
const MAX_SOUNDS: usize = 48;
/// Biggest file of a sound in bytes
const MAX_SIZE: isize = 1_000_000;

async fn managed(db: &Database, user: &User, target: Reference<'_>) -> Result<Server> {
    let server = target.as_server(db).await?;
    let mut query = DatabasePermissionQuery::new(db, user).server(&server);
    calculate_server_permissions(&mut query)
        .await
        .throw_if_lacking_channel_permission(ChannelPermission::ManageCustomisation)?;
    Ok(server)
}

async fn save(db: &Database, server: &mut Server, sounds: Vec<v0::ServerSound>) -> Result<()> {
    let partial = PartialServer {
        sounds: Some(sounds),
        ..Default::default()
    };
    server.update(db, partial, vec![]).await
}

/// # Add a sound
///
/// Adds a short sound that members can play in calls.
#[openapi(tag = "Server Customisation")]
#[post("/<target>/sounds", data = "<data>")]
pub async fn add_sound(
    db: &State<Database>,
    user: User,
    target: Reference<'_>,
    data: Json<v0::DataCreateSound>,
) -> Result<Json<v0::ServerSound>> {
    let data = data.into_inner();
    data.validate().map_err(|error| {
        create_error!(FailedValidation {
            error: error.to_string()
        })
    })?;

    let mut server = managed(db, &user, target).await?;
    if server.sounds.len() >= MAX_SOUNDS {
        return Err(create_error!(InvalidOperation));
    }

    let file = db.fetch_attachment("attachments", &data.file).await?;
    // a browser may call a recording without a picture a video
    let kind = file.as_hash(db).await?.content_type;
    if file.size > MAX_SIZE || !(kind.starts_with("audio/") || kind.starts_with("video/")) {
        return Err(create_error!(InvalidProperty));
    }
    let file = File::use_server_sound(db, &data.file, &server.id, &user.id).await?;

    let sound = v0::ServerSound {
        id: Ulid::new().to_string(),
        name: data.name,
        emoji: data.emoji,
        file: file.id,
    };
    let sounds = [server.sounds.clone(), vec![sound.clone()]].concat();
    save(db, &mut server, sounds).await?;
    Ok(Json(sound))
}

/// # Remove a sound
#[openapi(tag = "Server Customisation")]
#[delete("/<target>/sounds/<sound_id>")]
pub async fn remove_sound(
    db: &State<Database>,
    user: User,
    target: Reference<'_>,
    sound_id: String,
) -> Result<Json<v0::Server>> {
    let mut server = managed(db, &user, target).await?;
    let mut sounds = server.sounds.clone();
    let index = sounds
        .iter()
        .position(|sound| sound.id == sound_id)
        .ok_or_else(|| create_error!(NotFound))?;
    let sound = sounds.remove(index);
    save(db, &mut server, sounds).await?;
    db.mark_attachment_as_deleted(&sound.file).await?;
    Ok(Json(server.into(db).await))
}
