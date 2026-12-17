use iso8601_timestamp::Timestamp;
use murphy_models::v0::ReportStatus;
use murphy_result::Result;

use crate::{
    Bot, DiscordLink, DiscoverRequestType, ReferenceDb, Report, Server, Snapshot, TeamCounts,
    TeamLogEntry, TeamMember, User,
};

use super::AbstractTeam;

fn newest<T>(mut items: Vec<T>, id: impl Fn(&T) -> String, limit: i64) -> Vec<T> {
    items.sort_by_key(|item| std::cmp::Reverse(id(item)));
    items.truncate(limit as usize);
    items
}

fn status_of(report: &Report) -> &'static str {
    match report.status {
        ReportStatus::Created {} => "Created",
        ReportStatus::Rejected { .. } => "Rejected",
        ReportStatus::Resolved { .. } => "Resolved",
    }
}

fn page<T>(items: Vec<T>, skip: u64, limit: i64) -> Vec<T> {
    items
        .into_iter()
        .skip(skip as usize)
        .take(limit as usize)
        .collect()
}

#[async_trait]
impl AbstractTeam for ReferenceDb {
    async fn fetch_team_member(&self, id: &str) -> Result<Option<TeamMember>> {
        Ok(self.team.lock().await.get(id).cloned())
    }

    async fn fetch_team(&self) -> Result<Vec<TeamMember>> {
        Ok(self.team.lock().await.values().cloned().collect())
    }

    async fn save_team_member(&self, member: &TeamMember) -> Result<()> {
        let mut team = self.team.lock().await;
        team.insert(member.id.clone(), member.clone());
        Ok(())
    }

    async fn delete_team_member(&self, id: &str) -> Result<()> {
        self.team.lock().await.remove(id);
        Ok(())
    }

    async fn insert_team_log(&self, entry: &TeamLogEntry) -> Result<()> {
        let mut log = self.team_log.lock().await;
        log.insert(entry.id.clone(), entry.clone());
        Ok(())
    }

    async fn fetch_team_log(
        &self,
        before: Option<&str>,
        target: Option<&str>,
        limit: i64,
    ) -> Result<Vec<TeamLogEntry>> {
        let log = self.team_log.lock().await;
        let found = log
            .values()
            .filter(|entry| before.is_none_or(|before| entry.id.as_str() < before))
            .filter(|entry| target.is_none() || entry.target.as_deref() == target)
            .cloned()
            .collect();
        Ok(newest(found, |entry| entry.id.clone(), limit))
    }

    async fn set_discord_link(&self, link: &DiscordLink) -> Result<()> {
        let mut links = self.discord_links.lock().await;
        links.insert(link.id.clone(), link.clone());
        Ok(())
    }

    async fn delete_discord_links(&self, user_id: &str) -> Result<()> {
        let mut links = self.discord_links.lock().await;
        links.retain(|_, link| link.user != user_id);
        Ok(())
    }

    async fn fetch_discord_links(&self, user_id: &str) -> Result<Vec<DiscordLink>> {
        let links = self.discord_links.lock().await;
        Ok(links
            .values()
            .filter(|link| link.user == user_id)
            .cloned()
            .collect())
    }

    async fn fetch_discord_link(&self, discord_id: &str) -> Result<Option<DiscordLink>> {
        Ok(self.discord_links.lock().await.get(discord_id).cloned())
    }

    async fn search_users(
        &self,
        name: &str,
        bots: bool,
        skip: u64,
        limit: i64,
    ) -> Result<(Vec<User>, u64)> {
        let name = name.to_lowercase();
        let users = self.users.lock().await;
        let found: Vec<User> = users
            .values()
            .filter(|user| {
                user.bot.is_some() == bots
                    && (user.username.to_lowercase().contains(&name)
                        || user
                            .display_name
                            .as_ref()
                            .is_some_and(|display| display.to_lowercase().contains(&name)))
            })
            .cloned()
            .collect();
        let total = found.len() as u64;
        let newest = newest(found, |user: &User| user.id.clone(), i64::MAX);
        Ok((page(newest, skip, limit), total))
    }

    async fn search_servers(
        &self,
        name: &str,
        skip: u64,
        limit: i64,
    ) -> Result<(Vec<Server>, u64)> {
        let name = name.to_lowercase();
        let servers = self.servers.lock().await;
        let found: Vec<Server> = servers
            .values()
            .filter(|server| server.name.to_lowercase().contains(&name))
            .cloned()
            .collect();
        let total = found.len() as u64;
        let newest = newest(found, |server: &Server| server.id.clone(), i64::MAX);
        Ok((page(newest, skip, limit), total))
    }

    async fn fetch_servers_by_owner(&self, user_id: &str) -> Result<Vec<Server>> {
        let servers = self.servers.lock().await;
        Ok(servers
            .values()
            .filter(|server| server.owner == user_id)
            .cloned()
            .collect())
    }

    async fn fetch_users_to_unsuspend(&self) -> Result<Vec<User>> {
        let now = Timestamp::now_utc();
        let users = self.users.lock().await;
        Ok(users
            .values()
            .filter(|user| user.suspended_until.is_some_and(|until| until <= now))
            .cloned()
            .collect())
    }

    async fn count_for_team(&self, today: &str, this_week: &str) -> Result<TeamCounts> {
        let users = self.users.lock().await;
        let people = |since: &str| {
            users
                .values()
                .filter(|user| user.bot.is_none() && user.id.as_str() >= since)
                .count() as u64
        };
        let servers = self.servers.lock().await;
        Ok(TeamCounts {
            people: people(""),
            people_today: people(today),
            people_this_week: people(this_week),
            servers: servers.len() as u64,
            servers_this_week: servers
                .keys()
                .filter(|id| id.as_str() >= this_week)
                .count() as u64,
            bots: self.bots.lock().await.len() as u64,
        })
    }

    async fn fetch_waiting_bots(&self) -> Result<Vec<Bot>> {
        let bots = self.bots.lock().await;
        Ok(bots
            .values()
            .filter(|bot| bot.listing_request.is_some())
            .cloned()
            .collect())
    }

    async fn fetch_reports(
        &self,
        status: &str,
        before: Option<&str>,
        limit: i64,
    ) -> Result<Vec<Report>> {
        let reports = self.safety_reports.lock().await;
        let found = reports
            .values()
            .filter(|report| status_of(report) == status)
            .filter(|report| before.is_none_or(|before| report.id.as_str() < before))
            .cloned()
            .collect();
        Ok(newest(found, |report: &Report| report.id.clone(), limit))
    }

    async fn fetch_report(&self, id: &str) -> Result<Report> {
        let reports = self.safety_reports.lock().await;
        reports
            .get(id)
            .cloned()
            .ok_or_else(|| create_error!(NotFound))
    }

    async fn save_report(&self, report: &Report) -> Result<()> {
        let mut reports = self.safety_reports.lock().await;
        reports.insert(report.id.clone(), report.clone());
        Ok(())
    }

    async fn count_open_reports(&self) -> Result<u64> {
        let reports = self.safety_reports.lock().await;
        Ok(reports
            .values()
            .filter(|report| status_of(report) == "Created")
            .count() as u64)
    }

    async fn fetch_snapshots(&self, report_id: &str) -> Result<Vec<Snapshot>> {
        let snapshots = self.safety_snapshots.lock().await;
        Ok(snapshots
            .values()
            .filter(|snapshot| snapshot.report_id == report_id)
            .cloned()
            .collect())
    }

    async fn delete_discover_ban(&self, item_type: DiscoverRequestType, item: &str) -> Result<()> {
        let mut bans = self.discover_bans.lock().await;
        bans.retain(|_, ban| ban.item_type != item_type || ban.item_id != item);
        Ok(())
    }
}
