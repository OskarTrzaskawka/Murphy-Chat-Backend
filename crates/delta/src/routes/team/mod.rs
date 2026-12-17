//! Panel of the Murphy team. It isn't part of the public documentation.

use serde::{Deserialize, Serialize};
use murphy_database::{iso8601_timestamp::Timestamp, Database, DiscoverRequestType, Server, User};
use murphy_models::v0;
use murphy_result::Result;
use rocket::Route;

mod bots;
mod members;
mod people;
mod reports;
mod servers;
mod start;

#[cfg(test)]
mod test;

pub fn routes() -> Vec<Route> {
    routes![
        start::access,
        start::stats,
        start::log,
        members::list_members,
        members::save_member,
        members::remove_member,
        bots::waiting_bots,
        bots::list_bots,
        bots::fetch_bot,
        bots::decide,
        people::search_people,
        people::fetch_person,
        people::set_badges,
        people::set_premium,
        people::suspend,
        people::unsuspend,
        servers::search_servers,
        servers::edit_server,
        servers::delete_server,
        reports::list_reports,
        reports::edit_report,
    ]
}

/// Most entries on one page of a list
const PAGE: i64 = 25;

/// One page of a list, and how many entries all pages have
#[derive(Serialize, Deserialize)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub total: u64,
}

impl<T> Page<T> {
    /// What was looked up by its id, all on one page
    fn single(items: Vec<T>) -> Page<T> {
        let total = items.len() as u64;
        Page { items, total }
    }
}

/// Pages start with 1
fn skip(page: Option<u32>) -> u64 {
    u64::from(page.unwrap_or(1).clamp(1, 100_000) - 1) * PAGE as u64
}

/// What the team sees about somebody
async fn describe(db: &Database, user: User) -> Result<v0::TeamPerson> {
    let now = Timestamp::now_utc();
    Ok(v0::TeamPerson {
        badges: user.get_badges().await,
        given_badges: user.badges.unwrap_or_default() as u32,
        flags: user.flags.unwrap_or_default() as u32,
        suspended_until: user.suspended_until,
        premium_until: user
            .active_entitlements()
            .await
            .into_iter()
            .filter(|entitlement| {
                entitlement.key == v0::EntitlementKey::UpcomingSubscription
                    && entitlement.expires_at > now
            })
            .map(|entitlement| entitlement.expires_at)
            .max(),
        owner: user.is_owner(),
        team: user.team_rights(db).await?.is_some(),
        bot: user.bot.is_some(),
        id: user.id,
        username: user.username,
        discriminator: user.discriminator,
        display_name: user.display_name,
        avatar: user.avatar.map(Into::into),
    })
}

async fn describe_server(db: &Database, server: Server) -> Result<v0::TeamServer> {
    Ok(v0::TeamServer {
        members: db.fetch_member_count(&server.id).await? as u32,
        banned_from_list: db
            .get_discover_ban(DiscoverRequestType::Server, &server.id)
            .await
            .is_ok(),
        listed: server.is_listed(),
        official: server.is_official(),
        id: server.id,
        name: server.name,
        description: server.description,
        icon: server.icon.map(Into::into),
        owner: server.owner,
    })
}

fn describe_log(entry: murphy_database::TeamLogEntry) -> v0::TeamLogEntry {
    v0::TeamLogEntry {
        id: entry.id,
        user: entry.user,
        action: entry.action,
        target: entry.target,
        name: entry.name,
        reason: entry.reason,
    }
}
