use murphy_database::{
    util::{permissions::DatabasePermissionQuery, reference::Reference},
    Database, Server, ServerEvent, User,
};
use murphy_models::v0;
use murphy_permissions::{
    calculate_channel_permissions, calculate_server_permissions, ChannelPermission,
};
use murphy_result::{create_error, Result};
use rocket::{serde::json::Json, State};
use rocket_empty::EmptyResponse;
use ulid::Ulid;
use validator::Validate;

use crate::util::planned::now;

/// Most events that a server can plan at once
const MAX_EVENTS: usize = 50;
const YEAR: i64 = 366 * 24 * 60 * 60 * 1000;

async fn can_see(db: &Database, user: &User, server: &Server, event: &ServerEvent) -> bool {
    let Some(id) = &event.channel else {
        return true;
    };
    let Ok(channel) = db.fetch_channel(id).await else {
        // it was deleted, the event is still on
        return true;
    };
    let mut query = DatabasePermissionQuery::new(db, user)
        .channel(&channel)
        .server(server);
    calculate_channel_permissions(&mut query)
        .await
        .has_channel_permission(ChannelPermission::ViewChannel)
}

/// Fetch an event that the user can see
async fn fetch(db: &Database, user: &User, server: &Server, id: &str) -> Result<ServerEvent> {
    let event = db.fetch_event(id).await?;
    if event.server != server.id || !can_see(db, user, server, &event).await {
        return Err(create_error!(NotFound));
    }
    Ok(event)
}

async fn check_manager(db: &Database, user: &User, server: &Server) -> Result<()> {
    let mut query = DatabasePermissionQuery::new(db, user).server(server);
    calculate_server_permissions(&mut query)
        .await
        .throw_if_lacking_channel_permission(ChannelPermission::ManageServer)
}

fn check(data: &v0::DataServerEvent, server: &Server) -> Result<()> {
    data.validate().map_err(|error| {
        create_error!(FailedValidation {
            error: error.to_string()
        })
    })?;

    let now = now();
    let end = data.ends_at.unwrap_or(data.starts_at + 1);
    if end <= data.starts_at || end <= now || data.starts_at > now + YEAR || end > now + 2 * YEAR {
        return Err(create_error!(InvalidProperty));
    }
    if data
        .channel
        .as_ref()
        .is_some_and(|id| !server.channels.contains(id))
    {
        return Err(create_error!(UnknownChannel));
    }
    Ok(())
}

/// # Fetch events
///
/// Fetches what is planned in a server, the next event first.
#[openapi(tag = "Server Information")]
#[get("/<target>/events")]
pub async fn list_events(
    db: &State<Database>,
    user: User,
    target: Reference<'_>,
) -> Result<Json<Vec<v0::ServerEvent>>> {
    let server = target.as_server(db).await?;
    db.fetch_member(&server.id, &user.id).await?;

    let mut events = vec![];
    for event in db.fetch_events(&server.id).await? {
        if can_see(db, &user, &server, &event).await {
            events.push(event.into_model(&user.id));
        }
    }
    Ok(Json(events))
}

/// # Plan an event
#[openapi(tag = "Server Information")]
#[post("/<target>/events", data = "<data>")]
pub async fn create_event(
    db: &State<Database>,
    user: User,
    target: Reference<'_>,
    data: Json<v0::DataServerEvent>,
) -> Result<Json<v0::ServerEvent>> {
    let data = data.into_inner();
    let server = target.as_server(db).await?;
    check_manager(db, &user, &server).await?;
    check(&data, &server)?;
    if data.starts_at < now() - 60_000 || db.fetch_events(&server.id).await?.len() >= MAX_EVENTS {
        return Err(create_error!(InvalidOperation));
    }

    let event = ServerEvent {
        id: Ulid::new().to_string(),
        server: server.id,
        creator: user.id.clone(),
        name: data.name,
        description: data.description,
        starts_at: data.starts_at,
        ends_at: data.ends_at,
        channel: data.channel,
        place: data.place,
        weekly: data.weekly,
        interested: vec![user.id.clone()],
        reminded: 0,
    };
    db.save_event(&event).await?;
    Ok(Json(event.into_model(&user.id)))
}

/// # Change an event
#[openapi(tag = "Server Information")]
#[put("/<target>/events/<event_id>", data = "<data>")]
pub async fn edit_event(
    db: &State<Database>,
    user: User,
    target: Reference<'_>,
    event_id: String,
    data: Json<v0::DataServerEvent>,
) -> Result<Json<v0::ServerEvent>> {
    let data = data.into_inner();
    let server = target.as_server(db).await?;
    check_manager(db, &user, &server).await?;
    let before = fetch(db, &user, &server, &event_id).await?;
    check(&data, &server)?;

    let event = ServerEvent {
        // it needs a new reminder at another time
        reminded: if before.starts_at == data.starts_at {
            before.reminded
        } else {
            0
        },
        name: data.name,
        description: data.description,
        starts_at: data.starts_at,
        ends_at: data.ends_at,
        channel: data.channel,
        place: data.place,
        weekly: data.weekly,
        ..before
    };
    db.save_event(&event).await?;
    Ok(Json(event.into_model(&user.id)))
}

/// # Call off an event
#[openapi(tag = "Server Information")]
#[delete("/<target>/events/<event_id>")]
pub async fn delete_event(
    db: &State<Database>,
    user: User,
    target: Reference<'_>,
    event_id: String,
) -> Result<EmptyResponse> {
    let server = target.as_server(db).await?;
    check_manager(db, &user, &server).await?;
    let event = fetch(db, &user, &server, &event_id).await?;
    db.delete_event(&event.id).await.map(|_| EmptyResponse)
}

async fn set_interest(
    db: &Database,
    user: &User,
    target: Reference<'_>,
    event_id: &str,
    interested: bool,
) -> Result<Json<v0::ServerEvent>> {
    let server = target.as_server(db).await?;
    db.fetch_member(&server.id, &user.id).await?;
    fetch(db, user, &server, event_id).await?;
    db.set_event_interest(event_id, &user.id, interested)
        .await?;
    let event = db.fetch_event(event_id).await?;
    Ok(Json(event.into_model(&user.id)))
}

/// # Come to an event
///
/// You get a reminder 15 minutes before it starts and when it starts.
#[openapi(tag = "Server Information")]
#[put("/<target>/events/<event_id>/interest")]
pub async fn join_event(
    db: &State<Database>,
    user: User,
    target: Reference<'_>,
    event_id: String,
) -> Result<Json<v0::ServerEvent>> {
    set_interest(db, &user, target, &event_id, true).await
}

/// # Don't come to an event
#[openapi(tag = "Server Information")]
#[delete("/<target>/events/<event_id>/interest")]
pub async fn leave_event(
    db: &State<Database>,
    user: User,
    target: Reference<'_>,
    event_id: String,
) -> Result<Json<v0::ServerEvent>> {
    set_interest(db, &user, target, &event_id, false).await
}

#[cfg(test)]
mod test;
