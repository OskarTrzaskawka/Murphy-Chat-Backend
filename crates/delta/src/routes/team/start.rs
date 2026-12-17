use std::{
    collections::HashSet,
    time::{Duration, SystemTime},
};

use murphy_database::{Account, Database, User};
use murphy_models::v0::{self, TeamPermission};
use murphy_result::Result;
use rocket::{serde::json::Json, State};
use ulid::Ulid;

use super::{describe, describe_log};
use crate::util::team::TeamUser;

/// Entries on one page of the log
const PAGE: i64 = 50;

/// What whoever asks may do. Everybody may ask, so that the app knows whether
/// to show the panel.
#[get("/me")]
pub async fn access(
    db: &State<Database>,
    user: User,
    account: Account,
) -> Result<Json<v0::TeamAccess>> {
    let rights = user.team_rights(db).await?;
    let two_step = account.mfa.is_active();
    let needs_two_step = rights.is_some_and(|rights| !rights.owner) && !two_step;
    let allowed =
        |permission| !needs_two_step && rights.is_some_and(|rights| rights.allows(permission));

    Ok(Json(v0::TeamAccess {
        member: rights.is_some(),
        owner: rights.is_some_and(|rights| rights.owner),
        permissions: rights.map(|rights| rights.permissions).unwrap_or_default(),
        needs_two_step,
        two_step: rights.is_some() && two_step,
        waiting_bots: if allowed(TeamPermission::Bots) {
            db.fetch_waiting_bots().await?.len() as u32
        } else {
            0
        },
        open_reports: if allowed(TeamPermission::Reports) {
            db.count_open_reports().await? as u32
        } else {
            0
        },
    }))
}

/// Id that something created at that time would have
fn id_since(ago: Duration) -> String {
    Ulid::from_parts(
        Ulid::from_datetime(SystemTime::now() - ago).timestamp_ms(),
        0,
    )
    .to_string()
}

#[get("/stats")]
pub async fn stats(db: &State<Database>, _team: TeamUser) -> Result<Json<v0::TeamStats>> {
    const DAY: Duration = Duration::from_secs(86_400);
    let counts = db
        .count_for_team(&id_since(DAY), &id_since(DAY * 7))
        .await?;

    Ok(Json(v0::TeamStats {
        people: counts.people,
        people_today: counts.people_today,
        people_this_week: counts.people_this_week,
        servers: counts.servers,
        servers_this_week: counts.servers_this_week,
        bots: counts.bots,
        team: db.fetch_team().await?.len() as u64,
    }))
}

#[get("/log?<before>")]
pub async fn log(
    db: &State<Database>,
    team: TeamUser,
    before: Option<&str>,
) -> Result<Json<v0::TeamLogResponse>> {
    team.may(TeamPermission::Log)?;

    let entries = db.fetch_team_log(before, None, PAGE).await?;
    let ids: Vec<String> = entries
        .iter()
        .map(|entry| entry.user.clone())
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let mut people = vec![];
    for user in db.fetch_users(&ids).await? {
        people.push(describe(db, user).await?);
    }

    Ok(Json(v0::TeamLogResponse {
        entries: entries.into_iter().map(describe_log).collect(),
        people,
    }))
}
