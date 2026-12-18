use murphy_database::{
    events::client::EventV1,
    util::{permissions::DatabasePermissionQuery, reference::Reference},
    voice::{is_in_voice_channel, UserVoiceChannel},
    Database, User,
};
use murphy_permissions::{calculate_channel_permissions, ChannelPermission};
use murphy_result::{create_error, Result};
use redis_kiss::{get_connection, redis};
use rocket::State;
use rocket_empty::EmptyResponse;

/// # Play a sound
///
/// Plays a sound of the server for everybody in the call that you are in.
#[openapi(tag = "Voice")]
#[post("/<target>/sounds/<sound_id>")]
pub async fn play_sound(
    db: &State<Database>,
    user: User,
    target: Reference<'_>,
    sound_id: String,
) -> Result<EmptyResponse> {
    let channel = target.as_channel(db).await?;
    let mut query = DatabasePermissionQuery::new(db, &user).channel(&channel);
    calculate_channel_permissions(&mut query)
        .await
        .throw_if_lacking_channel_permission(ChannelPermission::Speak)?;

    let server = db
        .fetch_server(channel.server().ok_or_else(|| create_error!(NotFound))?)
        .await?;
    let sound = server
        .sounds
        .into_iter()
        .find(|sound| sound.id == sound_id)
        .ok_or_else(|| create_error!(NotFound))?;

    if !is_in_voice_channel(&user.id, &UserVoiceChannel::from_channel(&channel)).await? {
        return Err(create_error!(NotConnected));
    }

    // one each second, or nobody could talk anymore
    if let Ok(conn) = get_connection().await {
        let free: Option<String> = redis::cmd("SET")
            .arg(format!("sound:{}", user.id))
            .arg("1")
            .arg("NX")
            .arg("EX")
            .arg(1)
            .query_async(&mut conn.into_inner())
            .await
            .unwrap_or(Some(String::new()));
        if free.is_none() {
            return Ok(EmptyResponse);
        }
    }

    EventV1::SoundPlayed {
        id: channel.id().to_string(),
        user: user.id,
        sound,
    }
    .p(channel.id().to_string())
    .await;

    Ok(EmptyResponse)
}
