use iso8601_timestamp::Timestamp;

auto_derived!(
    /// Somebody who may use the panel of the Murphy team
    pub struct TeamMember {
        /// Id of the account, or `discord:` and the id on Discord until they log in
        #[serde(rename = "_id")]
        pub id: String,
        /// Bits of `v0::TeamPermission`
        pub permissions: i64,
        #[serde(skip_serializing_if = "Option::is_none")]
        pub note: Option<String>,
        /// Who let them in
        pub added_by: String,
        pub added_at: Timestamp,
    }

    /// Something that the team has done. Nothing ever changes or deletes these.
    pub struct TeamLogEntry {
        #[serde(rename = "_id")]
        pub id: String,
        /// Who did it
        pub user: String,
        pub action: String,
        /// Whom or what it is about
        #[serde(skip_serializing_if = "Option::is_none")]
        pub target: Option<String>,
        /// Name of the target at that time
        #[serde(skip_serializing_if = "Option::is_none")]
        pub name: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        pub reason: Option<String>,
    }

    /// Account on Discord that belongs to an account here
    pub struct DiscordLink {
        /// Id on Discord
        #[serde(rename = "_id")]
        pub id: String,
        /// Id of the account here
        pub user: String,
    }
);

/// What the first page of the panel counts
#[derive(Debug, Default, Clone)]
pub struct TeamCounts {
    pub people: u64,
    pub people_today: u64,
    pub people_this_week: u64,
    pub servers: u64,
    pub servers_this_week: u64,
    pub bots: u64,
}
