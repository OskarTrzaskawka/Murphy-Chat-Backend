use bson::Document;
use futures::StreamExt;
use iso8601_timestamp::Timestamp;
use mongodb::options::{FindOptions, ReplaceOptions};
use murphy_result::Result;
use serde::de::DeserializeOwned;

use crate::{
    Bot, DiscordLink, DiscoverRequestType, MongoDb, Report, Server, Snapshot, TeamCounts,
    TeamLogEntry, TeamMember, User,
};

use super::AbstractTeam;

static TEAM: &str = "team";
static LOG: &str = "team_log";
static LINKS: &str = "discord_links";
static REPORTS: &str = "safety_reports";

impl MongoDb {
    async fn newest<T>(&self, col: &'static str, filter: Document, limit: i64) -> Result<Vec<T>>
    where
        T: DeserializeOwned + Unpin + Send + Sync,
    {
        let options = FindOptions::builder()
            .limit(limit)
            .sort(doc! { "_id": -1_i32 })
            .build();
        self.find_with_options(col, filter, options)
            .await
            .map_err(|_| create_database_error!("find", col))
    }

    /// One page of a list, and how many entries all pages have
    async fn page<T>(
        &self,
        col: &'static str,
        filter: Document,
        skip: u64,
        limit: i64,
    ) -> Result<(Vec<T>, u64)>
    where
        T: DeserializeOwned + Unpin + Send + Sync,
    {
        let total = self.count(col, filter.clone()).await?;
        let options = FindOptions::builder()
            .skip(skip)
            .limit(limit)
            .sort(doc! { "_id": -1_i32 })
            .build();
        let found = self
            .find_with_options(col, filter, options)
            .await
            .map_err(|_| create_database_error!("find", col))?;
        Ok((found, total))
    }

    async fn replace<T>(&self, col: &'static str, id: &str, document: &T) -> Result<()>
    where
        T: serde::Serialize + Send + Sync,
    {
        self.col::<T>(col)
            .replace_one(doc! { "_id": id }, document)
            .with_options(ReplaceOptions::builder().upsert(true).build())
            .await
            .map(|_| ())
            .map_err(|_| create_database_error!("replace_one", col))
    }

    async fn count(&self, col: &'static str, filter: Document) -> Result<u64> {
        self.col::<Document>(col)
            .count_documents(filter)
            .await
            .map_err(|_| create_database_error!("count_documents", col))
    }
}

#[async_trait]
impl AbstractTeam for MongoDb {
    async fn fetch_team_member(&self, id: &str) -> Result<Option<TeamMember>> {
        query!(self, find_one_by_id, TEAM, id)
    }

    async fn fetch_team(&self) -> Result<Vec<TeamMember>> {
        query!(self, find, TEAM, doc! {})
    }

    async fn save_team_member(&self, member: &TeamMember) -> Result<()> {
        self.replace(TEAM, &member.id, member).await
    }

    async fn delete_team_member(&self, id: &str) -> Result<()> {
        query!(self, delete_one_by_id, TEAM, id).map(|_| ())
    }

    async fn insert_team_log(&self, entry: &TeamLogEntry) -> Result<()> {
        query!(self, insert_one, LOG, entry).map(|_| ())
    }

    async fn fetch_team_log(
        &self,
        before: Option<&str>,
        target: Option<&str>,
        limit: i64,
    ) -> Result<Vec<TeamLogEntry>> {
        let mut filter = doc! {};
        if let Some(before) = before {
            filter.insert("_id", doc! { "$lt": before });
        }
        if let Some(target) = target {
            filter.insert("target", target);
        }
        self.newest(LOG, filter, limit).await
    }

    async fn set_discord_link(&self, link: &DiscordLink) -> Result<()> {
        self.replace(LINKS, &link.id, link).await
    }

    async fn delete_discord_links(&self, user_id: &str) -> Result<()> {
        self.col::<Document>(LINKS)
            .delete_many(doc! { "user": user_id })
            .await
            .map(|_| ())
            .map_err(|_| create_database_error!("delete_many", LINKS))
    }

    async fn fetch_discord_links(&self, user_id: &str) -> Result<Vec<DiscordLink>> {
        query!(self, find, LINKS, doc! { "user": user_id })
    }

    async fn fetch_discord_link(&self, discord_id: &str) -> Result<Option<DiscordLink>> {
        query!(self, find_one_by_id, LINKS, discord_id)
    }

    async fn search_users(
        &self,
        name: &str,
        bots: bool,
        skip: u64,
        limit: i64,
    ) -> Result<(Vec<User>, u64)> {
        // whatever somebody types is only text, never a pattern
        let mut filter = doc! { "bot": { "$exists": bots } };
        if !name.is_empty() {
            let name = doc! { "$regex": regex::escape(name), "$options": "i" };
            filter.insert(
                "$or",
                vec![doc! { "username": name.clone() }, doc! { "display_name": name }],
            );
        }
        self.page("users", filter, skip, limit).await
    }

    async fn search_servers(
        &self,
        name: &str,
        skip: u64,
        limit: i64,
    ) -> Result<(Vec<Server>, u64)> {
        let filter = doc! { "name": { "$regex": regex::escape(name), "$options": "i" } };
        self.page("servers", filter, skip, limit).await
    }

    async fn fetch_servers_by_owner(&self, user_id: &str) -> Result<Vec<Server>> {
        query!(self, find, "servers", doc! { "owner": user_id })
    }

    async fn fetch_users_to_unsuspend(&self) -> Result<Vec<User>> {
        // times are stored as text, so they are compared here
        let now = Timestamp::now_utc();
        Ok(self
            .col::<User>("users")
            .find(doc! { "suspended_until": { "$exists": true } })
            .await
            .map_err(|_| create_database_error!("find", "users"))?
            .filter_map(|user| async { user.ok() })
            .collect::<Vec<User>>()
            .await
            .into_iter()
            .filter(|user| user.suspended_until.is_some_and(|until| until <= now))
            .collect())
    }

    async fn count_for_team(&self, today: &str, this_week: &str) -> Result<TeamCounts> {
        let people = |since: &str| {
            doc! { "bot": { "$exists": false }, "_id": { "$gte": since } }
        };
        Ok(TeamCounts {
            people: self.count("users", people("")).await?,
            people_today: self.count("users", people(today)).await?,
            people_this_week: self.count("users", people(this_week)).await?,
            servers: self.count("servers", doc! {}).await?,
            servers_this_week: self
                .count("servers", doc! { "_id": { "$gte": this_week } })
                .await?,
            bots: self.count("bots", doc! {}).await?,
        })
    }

    async fn fetch_waiting_bots(&self) -> Result<Vec<Bot>> {
        query!(
            self,
            find,
            "bots",
            doc! { "listing_request": { "$exists": true } }
        )
    }

    async fn fetch_reports(
        &self,
        status: &str,
        before: Option<&str>,
        limit: i64,
    ) -> Result<Vec<Report>> {
        let mut filter = doc! { "status": status };
        if let Some(before) = before {
            filter.insert("_id", doc! { "$lt": before });
        }
        self.newest(REPORTS, filter, limit).await
    }

    async fn fetch_report(&self, id: &str) -> Result<Report> {
        query!(self, find_one_by_id, REPORTS, id)?.ok_or_else(|| create_error!(NotFound))
    }

    async fn save_report(&self, report: &Report) -> Result<()> {
        self.replace(REPORTS, &report.id, report).await
    }

    async fn count_open_reports(&self) -> Result<u64> {
        self.count(REPORTS, doc! { "status": "Created" }).await
    }

    async fn fetch_snapshots(&self, report_id: &str) -> Result<Vec<Snapshot>> {
        query!(
            self,
            find,
            "safety_snapshots",
            doc! { "report_id": report_id }
        )
    }

    async fn delete_discover_ban(&self, item_type: DiscoverRequestType, item: &str) -> Result<()> {
        self.col::<Document>("discover_bans")
            .delete_many(doc! {
                "type": bson::to_bson(&item_type).expect("failed to serialize"),
                "item_id": item
            })
            .await
            .map(|_| ())
            .map_err(|_| create_database_error!("delete_many", "discover_bans"))
    }
}
