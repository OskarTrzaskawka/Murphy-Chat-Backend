use super::{BotListing, File};

use iso8601_timestamp::Timestamp;

#[cfg(feature = "validator")]
use validator::Validate;

/// What somebody on the Murphy team may do, one bit each
///
/// Owners may do everything, and only they decide who is on the team.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum TeamPermission {
    /// Check bots before they get into the public list, and shut them down
    Bots = 1,
    /// Look people up, suspend them and give them back their account
    People = 2,
    /// Give and take badges, except those of the team
    Badges = 4,
    /// Give and take Murphy Premium
    Premium = 8,
    /// Look servers up and take them out of the public list
    Servers = 16,
    /// Read and close reports
    Reports = 32,
    /// Read what the team has done
    Log = 64,
}

impl TeamPermission {
    /// Every bit that there is
    pub const ALL: u32 = 127;
}

auto_derived!(
    /// What the person who asks may do in the panel of the team
    pub struct TeamAccess {
        /// Whether they are on the team at all
        pub member: bool,
        /// Whether they may do everything, and decide who is on the team
        pub owner: bool,
        pub permissions: u32,
        /// They have to turn on two-step verification before they get in
        pub needs_two_step: bool,
        /// Whether two-step verification is on
        pub two_step: bool,
        /// Bots that wait for somebody to check them
        pub waiting_bots: u32,
        /// Reports that nobody has closed yet
        pub open_reports: u32,
    }

    /// Somebody on the team
    pub struct TeamMember {
        /// Id of the account, or `discord:` and the id on Discord until they log in
        #[cfg_attr(feature = "serde", serde(rename = "_id"))]
        pub id: String,
        pub permissions: u32,
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        pub note: Option<String>,
        /// Who let them in, and when
        pub added_by: String,
        pub added_at: Timestamp,
        /// Their account, unless they haven't logged in yet
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        pub person: Option<TeamPerson>,
        /// Whether they can't get in until they turn on two-step verification
        pub needs_two_step: bool,
    }

    /// Let somebody into the team, or change what they may do
    #[cfg_attr(feature = "validator", derive(Validate))]
    pub struct DataTeamMember {
        pub permissions: u32,
        #[cfg_attr(feature = "validator", validate(length(max = 200)))]
        pub note: Option<String>,
    }

    /// Something that the team has done
    pub struct TeamLogEntry {
        #[cfg_attr(feature = "serde", serde(rename = "_id"))]
        pub id: String,
        /// Who did it
        pub user: String,
        pub action: String,
        /// Whom or what it is about
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        pub target: Option<String>,
        /// Name of the target at that time
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        pub name: Option<String>,
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        pub reason: Option<String>,
    }

    /// Part of the log, with the names of those who are in it
    pub struct TeamLogResponse {
        pub entries: Vec<TeamLogEntry>,
        pub people: Vec<TeamPerson>,
    }

    /// Numbers on the first page of the panel
    pub struct TeamStats {
        pub people: u64,
        pub people_today: u64,
        pub people_this_week: u64,
        pub servers: u64,
        pub servers_this_week: u64,
        pub bots: u64,
        pub team: u64,
    }

    /// A person or a bot, as the team sees them
    pub struct TeamPerson {
        #[cfg_attr(feature = "serde", serde(rename = "_id"))]
        pub id: String,
        pub username: String,
        pub discriminator: String,
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        pub display_name: Option<String>,
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        pub avatar: Option<File>,
        pub bot: bool,
        /// All badges, also those that people get by themselves
        pub badges: u32,
        /// Badges that were given by hand
        pub given_badges: u32,
        pub flags: u32,
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        pub suspended_until: Option<Timestamp>,
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        pub premium_until: Option<Timestamp>,
        /// Whether they are on the team, so only owners may touch them
        pub team: bool,
        pub owner: bool,
    }

    /// Everything about a person that the team may know. Not their email.
    pub struct TeamPersonDetails {
        pub person: TeamPerson,
        pub discord: bool,
        pub two_step: bool,
        pub online: bool,
        pub memberships: u32,
        pub servers: Vec<TeamServer>,
        pub bots: Vec<TeamPerson>,
        /// What the team has done about them
        pub log: Vec<TeamLogEntry>,
    }

    /// A server, as the team sees it
    pub struct TeamServer {
        #[cfg_attr(feature = "serde", serde(rename = "_id"))]
        pub id: String,
        pub name: String,
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        pub description: Option<String>,
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        pub icon: Option<File>,
        pub owner: String,
        pub members: u32,
        pub listed: bool,
        pub official: bool,
        /// Whether it may never be in the public list again
        pub banned_from_list: bool,
    }

    /// A bot, as the team sees it
    pub struct TeamBot {
        pub person: TeamPerson,
        pub owner: TeamPerson,
        pub public: bool,
        pub verified: bool,
        pub listed: bool,
        /// Servers that use it
        pub servers: u32,
        /// Permissions that it asks for when somebody invites it
        pub permissions: i64,
        /// What its owner wants to show in the public list
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        pub request: Option<BotListing>,
        /// What the public list shows right now
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        pub listing: Option<BotListing>,
        pub owner_bots: u32,
    }

    /// Answer to somebody who wants their bot in the public list
    pub enum BotDecision {
        /// It works and is safe
        Approve,
        /// Something has to change first
        Reject,
        /// Take it out of the list, it isn't safe any more
        Revoke,
        /// Delete it and remove it from every server at once
        ShutDown,
    }

    #[cfg_attr(feature = "validator", derive(Validate))]
    pub struct DataBotDecision {
        pub decision: BotDecision,
        #[cfg_attr(feature = "validator", validate(length(max = 500)))]
        pub reason: Option<String>,
    }

    /// Change the badges of somebody
    pub struct DataTeamBadges {
        pub badges: u32,
    }

    /// Keep somebody out
    #[cfg_attr(feature = "validator", derive(Validate))]
    pub struct DataTeamSuspend {
        /// For how long, or for good if there is no number
        #[cfg_attr(feature = "validator", validate(range(min = 1, max = 365)))]
        pub days: Option<u32>,
        #[cfg_attr(feature = "validator", validate(length(min = 3, max = 300)))]
        pub reason: String,
    }

    /// Give Murphy Premium
    #[cfg_attr(feature = "validator", derive(Validate))]
    pub struct DataTeamPremium {
        /// For how long, none takes it away
        #[cfg_attr(feature = "validator", validate(range(min = 0, max = 3660)))]
        pub days: u32,
    }

    /// Change a server
    #[cfg_attr(feature = "validator", derive(Validate))]
    pub struct DataTeamServer {
        /// Whether it belongs to the team, only owners may change this
        pub official: Option<bool>,
        /// Whether it may be in the public list
        pub banned_from_list: Option<bool>,
        #[cfg_attr(feature = "validator", validate(length(max = 300)))]
        pub reason: Option<String>,
    }

    /// Why something is deleted
    #[cfg_attr(feature = "validator", derive(Validate))]
    pub struct DataTeamReason {
        #[cfg_attr(feature = "validator", validate(length(min = 3, max = 300)))]
        pub reason: String,
    }

    /// Something that people complained about
    pub struct TeamReport {
        #[cfg_attr(feature = "serde", serde(rename = "_id"))]
        pub id: String,
        pub author: Option<TeamPerson>,
        /// `Message`, `Server` or `User`
        pub kind: String,
        /// Id of what they complained about
        pub target: String,
        /// Person behind it
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        pub about: Option<TeamPerson>,
        pub why: String,
        pub context: String,
        /// Text of the message at that time
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        pub content: Option<String>,
        /// `Created`, `Resolved` or `Rejected`
        pub status: String,
        pub notes: String,
    }

    /// Close a report, or open it again
    #[cfg_attr(feature = "validator", derive(Validate))]
    pub struct DataTeamReport {
        /// `Created`, `Resolved` or `Rejected`
        pub status: String,
        #[cfg_attr(feature = "validator", validate(length(max = 1000)))]
        pub notes: String,
    }
);
