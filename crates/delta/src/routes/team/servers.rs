use murphy_database::{
    util::reference::Reference, Database, DiscoverRequestType, PartialServer, TeamLogEntry,
};
use murphy_models::v0::{self, TeamPermission};
use murphy_result::{create_error, Result};
use rocket::{serde::json::Json, State};
use rocket_empty::EmptyResponse;
use validator::Validate;

use super::{describe_server, skip, Page, PAGE};
use crate::util::team::TeamUser;

/// Bit in the flags of servers that belong to the team
const OFFICIAL: i32 = 1;

#[get("/servers?<query>&<page>")]
pub async fn search_servers(
    db: &State<Database>,
    team: TeamUser,
    query: Option<&str>,
    page: Option<u32>,
) -> Result<Json<Page<v0::TeamServer>>> {
    team.may(TeamPermission::Servers)?;

    let query = query.unwrap_or_default().trim();
    if query.len() > 64 {
        return Err(create_error!(InvalidProperty));
    }

    let (servers, total) = if query.len() == 26 && ulid::Ulid::from_string(query).is_ok() {
        let found: Vec<_> = db.fetch_server(query).await.into_iter().collect();
        let total = found.len() as u64;
        (found, total)
    } else {
        db.search_servers(query, skip(page), PAGE).await?
    };

    let mut found = vec![];
    for server in servers {
        found.push(describe_server(db, server).await?);
    }
    Ok(Json(Page {
        items: found,
        total,
    }))
}

#[patch("/servers/<server>", data = "<data>")]
pub async fn edit_server(
    db: &State<Database>,
    team: TeamUser,
    server: Reference<'_>,
    data: Json<v0::DataTeamServer>,
) -> Result<Json<v0::TeamServer>> {
    team.may(TeamPermission::Servers)?;
    let data = data.into_inner();
    data.validate().map_err(|error| {
        create_error!(FailedValidation {
            error: error.to_string()
        })
    })?;

    let mut server = server.as_server(db).await?;
    let (id, name) = (server.id.clone(), server.name.clone());
    let mut partial = PartialServer::default();
    let mut actions = vec![];

    if let Some(official) = data.official {
        team.must_own()?;
        let flags = server.flags.unwrap_or_default();
        partial.flags = Some(if official {
            flags | OFFICIAL
        } else {
            flags & !OFFICIAL
        });
        actions.push(if official {
            "server_official"
        } else {
            "server_not_official"
        });
    }

    if let Some(banned) = data.banned_from_list {
        // never twice, so that taking it back takes all of it back
        db.delete_discover_ban(DiscoverRequestType::Server, &id)
            .await?;
        if banned {
            db.insert_discover_ban(DiscoverRequestType::Server, &id)
                .await?;
            partial.discoverable = Some(false);
        }
        actions.push(if banned {
            "server_unlist"
        } else {
            "server_allow"
        });
    }

    if partial.flags.is_some() || partial.discoverable.is_some() {
        server.update(db, partial, vec![]).await?;
    }
    for action in actions {
        TeamLogEntry::write(
            db,
            &team.user,
            action,
            Some((&id, &name)),
            data.reason.clone(),
        )
        .await?;
    }

    describe_server(db, server).await.map(Json)
}

#[delete("/servers/<server>", data = "<data>")]
pub async fn delete_server(
    db: &State<Database>,
    team: TeamUser,
    server: Reference<'_>,
    data: Json<v0::DataTeamReason>,
) -> Result<EmptyResponse> {
    team.must_own()?;
    team.confirmed()?;
    let data = data.into_inner();
    data.validate().map_err(|error| {
        create_error!(FailedValidation {
            error: error.to_string()
        })
    })?;

    let server = server.as_server(db).await?;
    if server.is_official() {
        return Err(create_error!(InvalidOperation));
    }
    let (id, name) = (server.id.clone(), server.name.clone());
    server.delete(db).await?;
    TeamLogEntry::write(
        db,
        &team.user,
        "server_delete",
        Some((&id, &name)),
        Some(data.reason),
    )
    .await
    .map(|_| EmptyResponse)
}
