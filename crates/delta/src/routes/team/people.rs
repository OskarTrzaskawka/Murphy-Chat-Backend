use std::time::SystemTime;

use murphy_database::{
    iso8601_timestamp::{Duration, Timestamp},
    Database, Entitlement, PartialUser, TeamLogEntry, User, TEAM_BADGES,
};
use murphy_models::v0::{self, EntitlementKey, TeamPermission};
use murphy_result::{create_error, Result};
use rocket::{serde::json::Json, State};
use rocket_empty::EmptyResponse;
use validator::Validate;

use super::{describe, describe_log, describe_server, skip, Page, PAGE};
use crate::util::team::TeamUser;

/// Bits of badges that exist
const BADGES: u32 = 0x7ff;

/// Look people up by their name, id or id on Discord, or list everybody
#[get("/people?<query>&<page>")]
pub async fn search_people(
    db: &State<Database>,
    team: TeamUser,
    query: Option<&str>,
    page: Option<u32>,
) -> Result<Json<Page<v0::TeamPerson>>> {
    team.may(TeamPermission::People)
        .or_else(|_| team.may(TeamPermission::Badges))
        .or_else(|_| team.may(TeamPermission::Premium))?;

    let query = query.unwrap_or_default().trim().trim_start_matches('@');
    if query.len() > 64 {
        return Err(create_error!(InvalidProperty));
    }

    let mut total = None;
    let users: Vec<User> = if query.len() == 26 && ulid::Ulid::from_string(query).is_ok() {
        db.fetch_user(query).await.into_iter().collect()
    } else if query.len() >= 17 && query.bytes().all(|b| b.is_ascii_digit()) {
        match db.fetch_discord_link(query).await? {
            Some(link) => db.fetch_user(&link.user).await.into_iter().collect(),
            None => vec![],
        }
    } else if let Some((name, number)) = query.rsplit_once('#') {
        db.fetch_user_by_username(name, number)
            .await
            .into_iter()
            .collect()
    } else {
        let (users, count) = db.search_users(query, false, skip(page), PAGE).await?;
        total = Some(count);
        users
    };

    let mut people = vec![];
    for user in users {
        people.push(describe(db, user).await?);
    }
    Ok(Json(match total {
        Some(total) => Page {
            items: people,
            total,
        },
        None => Page::single(people),
    }))
}

#[get("/people/<id>")]
pub async fn fetch_person(
    db: &State<Database>,
    team: TeamUser,
    id: &str,
) -> Result<Json<v0::TeamPersonDetails>> {
    team.may(TeamPermission::People)?;

    let user = db.fetch_user(id).await?;
    let mut servers = vec![];
    for server in db.fetch_servers_by_owner(id).await? {
        servers.push(describe_server(db, server).await?);
    }
    let mut bots = vec![];
    for bot in db.fetch_bots_by_user(id).await? {
        if let Ok(user) = db.fetch_user(&bot.id).await {
            bots.push(describe(db, user).await?);
        }
    }

    Ok(Json(v0::TeamPersonDetails {
        discord: !db.fetch_discord_links(id).await?.is_empty(),
        two_step: db
            .fetch_account(id)
            .await
            .is_ok_and(|account| account.mfa.is_active()),
        online: murphy_presence::is_online(id).await,
        memberships: db.fetch_all_memberships(id).await?.len() as u32,
        servers,
        bots,
        log: db
            .fetch_team_log(None, Some(id), 20)
            .await?
            .into_iter()
            .map(describe_log)
            .collect(),
        person: describe(db, user).await?,
    }))
}

#[put("/people/<id>/badges", data = "<data>")]
pub async fn set_badges(
    db: &State<Database>,
    team: TeamUser,
    id: &str,
    data: Json<v0::DataTeamBadges>,
) -> Result<Json<v0::TeamPerson>> {
    team.may(TeamPermission::Badges)?;

    let mut user = db.fetch_user(id).await?;
    let before = user.badges.unwrap_or_default() as u32;
    let after = data.badges & BADGES;

    // these say that somebody is one of us, and a founder may do everything
    if (before ^ after) & TEAM_BADGES != 0 {
        team.must_own()?;
        team.confirmed()?;
        // so that there is always somebody who can undo it
        if user.id == team.user.id {
            return Err(create_error!(InvalidOperation));
        }
        if user.bot.is_some() {
            return Err(create_error!(IsBot));
        }
    }

    user.update(
        db,
        PartialUser {
            badges: Some(after as i32),
            ..Default::default()
        },
        vec![],
    )
    .await?;
    TeamLogEntry::write(
        db,
        &team.user,
        "badges",
        Some((&user.id, &user.username)),
        Some(format!("{before} → {after}")),
    )
    .await?;
    describe(db, user).await.map(Json)
}

#[put("/people/<id>/premium", data = "<data>")]
pub async fn set_premium(
    db: &State<Database>,
    team: TeamUser,
    id: &str,
    data: Json<v0::DataTeamPremium>,
) -> Result<Json<v0::TeamPerson>> {
    team.may(TeamPermission::Premium)?;
    data.validate().map_err(|error| {
        create_error!(FailedValidation {
            error: error.to_string()
        })
    })?;

    let user = db.fetch_user(id).await?;
    if user.bot.is_some() {
        return Err(create_error!(IsBot));
    }

    let now = Timestamp::now_utc();
    let since = user
        .active_entitlements()
        .await
        .into_iter()
        .find(|entitlement| entitlement.key == EntitlementKey::UpcomingSubscription)
        .map(|entitlement| entitlement.since)
        .unwrap_or(now);
    let expires_at = if data.days == 0 {
        now.checked_sub(Duration::seconds(1))
    } else {
        now.checked_add(Duration::days(data.days as i64))
    }
    .ok_or_else(|| create_error!(InvalidProperty))?;
    User::grant(
        db,
        id,
        Entitlement {
            key: EntitlementKey::UpcomingSubscription,
            expires_at,
            revision: SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .map(|time| time.as_millis() as i64)
                .unwrap_or_default(),
            source: "team".to_string(),
            since,
            updated_at: now,
        },
    )
    .await?;
    TeamLogEntry::write(
        db,
        &team.user,
        "premium",
        Some((&user.id, &user.username)),
        Some(data.days.to_string()),
    )
    .await?;
    describe(db, db.fetch_user(id).await?).await.map(Json)
}

#[put("/people/<id>/suspension", data = "<data>")]
pub async fn suspend(
    db: &State<Database>,
    team: TeamUser,
    id: &str,
    data: Json<v0::DataTeamSuspend>,
) -> Result<Json<v0::TeamPerson>> {
    team.may(TeamPermission::People)?;
    team.confirmed()?;
    let data = data.into_inner();
    data.validate().map_err(|error| {
        create_error!(FailedValidation {
            error: error.to_string()
        })
    })?;

    let mut user = db.fetch_user(id).await?;
    if user.bot.is_some() {
        return Err(create_error!(IsBot));
    }
    team.may_touch(db, &user).await?;

    user.suspend(
        db,
        data.days.map(|days| days as usize),
        Some(vec![data.reason.clone()]),
    )
    .await?;
    TeamLogEntry::write(
        db,
        &team.user,
        "suspend",
        Some((&user.id, &user.username)),
        Some(match data.days {
            Some(days) => format!("{days} d: {}", data.reason),
            None => data.reason,
        }),
    )
    .await?;
    describe(db, user).await.map(Json)
}

#[delete("/people/<id>/suspension")]
pub async fn unsuspend(db: &State<Database>, team: TeamUser, id: &str) -> Result<EmptyResponse> {
    team.may(TeamPermission::People)?;

    let mut user = db.fetch_user(id).await?;
    team.may_touch(db, &user).await?;
    if user.flags.unwrap_or_default() & v0::UserFlags::SuspendedUntil as i32 == 0 {
        return Err(create_error!(NoEffect));
    }

    user.unsuspend(db).await?;
    TeamLogEntry::write(
        db,
        &team.user,
        "unsuspend",
        Some((&user.id, &user.username)),
        None,
    )
    .await
    .map(|_| EmptyResponse)
}
