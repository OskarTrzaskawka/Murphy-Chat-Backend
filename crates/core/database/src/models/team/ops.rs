use murphy_result::Result;

use crate::{
    Bot, DiscordLink, DiscoverRequestType, Report, Server, Snapshot, TeamCounts, TeamLogEntry,
    TeamMember, User,
};

#[cfg(feature = "mongodb")]
mod mongodb;
mod reference;

/// What only the panel of the Murphy team needs
#[async_trait]
pub trait AbstractTeam: Sync + Send {
    /// Fetch somebody on the team, by the id of the account or `discord:<id>`
    async fn fetch_team_member(&self, id: &str) -> Result<Option<TeamMember>>;

    /// Fetch everybody on the team
    async fn fetch_team(&self) -> Result<Vec<TeamMember>>;

    /// Add somebody to the team, or replace what they may do
    async fn save_team_member(&self, member: &TeamMember) -> Result<()>;

    /// Take somebody off the team
    async fn delete_team_member(&self, id: &str) -> Result<()>;

    /// Write into the log of the team
    async fn insert_team_log(&self, entry: &TeamLogEntry) -> Result<()>;

    /// Read the log, newest first
    async fn fetch_team_log(
        &self,
        before: Option<&str>,
        target: Option<&str>,
        limit: i64,
    ) -> Result<Vec<TeamLogEntry>>;

    /// Remember which account on Discord belongs to somebody
    async fn set_discord_link(&self, link: &DiscordLink) -> Result<()>;

    /// Forget every account on Discord that belongs to somebody
    async fn delete_discord_links(&self, user_id: &str) -> Result<()>;

    /// Fetch the accounts on Discord that belong to somebody
    async fn fetch_discord_links(&self, user_id: &str) -> Result<Vec<DiscordLink>>;

    /// Find out to whom an account on Discord belongs
    async fn fetch_discord_link(&self, discord_id: &str) -> Result<Option<DiscordLink>>;

    /// Find people or bots by a part of their name, the newest first. Without a
    /// name this finds everybody. Also tells how many there are in total.
    async fn search_users(
        &self,
        name: &str,
        bots: bool,
        skip: u64,
        limit: i64,
    ) -> Result<(Vec<User>, u64)>;

    /// Find servers by a part of their name, the newest first, and how many
    /// there are in total
    async fn search_servers(
        &self,
        name: &str,
        skip: u64,
        limit: i64,
    ) -> Result<(Vec<Server>, u64)>;

    /// Fetch the servers that belong to somebody
    async fn fetch_servers_by_owner(&self, user_id: &str) -> Result<Vec<Server>>;

    /// Fetch people whose suspension is over
    async fn fetch_users_to_unsuspend(&self) -> Result<Vec<User>>;

    /// Count what there is. The ids tell what is new, as they begin with a time.
    async fn count_for_team(&self, today: &str, this_week: &str) -> Result<TeamCounts>;

    /// Fetch bots that wait for somebody to check them, the oldest request first
    async fn fetch_waiting_bots(&self) -> Result<Vec<Bot>>;

    /// Fetch reports, newest first
    async fn fetch_reports(
        &self,
        status: &str,
        before: Option<&str>,
        limit: i64,
    ) -> Result<Vec<Report>>;

    /// Fetch one report
    async fn fetch_report(&self, id: &str) -> Result<Report>;

    /// Replace a report
    async fn save_report(&self, report: &Report) -> Result<()>;

    /// How many reports nobody has closed yet
    async fn count_open_reports(&self) -> Result<u64>;

    /// Fetch what somebody complained about, as it was at that time
    async fn fetch_snapshots(&self, report_id: &str) -> Result<Vec<Snapshot>>;

    /// Let something back into the public list
    async fn delete_discover_ban(&self, item_type: DiscoverRequestType, item: &str) -> Result<()>;
}
