use std::{collections::HashSet, str::FromStr, sync::OnceLock, time::Duration};

use crate::{
    AMQP, Channel, Database, File, Message, RatelimitEvent, Server,
    events::client::EventV1,
    util::email::{email_templates, send_email},
};

use futures::future::join_all;
use iso8601_timestamp::Timestamp;
use once_cell::sync::Lazy;
use rand::seq::SliceRandom;
use regex::{Regex, RegexBuilder};
use murphy_config::{FeaturesLimits, config};
use murphy_models::v0::{self, EntitlementKey, SYSTEM_USER_ID, UserBadges, UserFlags};
use murphy_presence::filter_online;
use murphy_result::{Result, create_error};
use serde_json::json;
use ulid::Ulid;

mod look;
mod privacy;
mod names;
mod premium;
mod relationships;
mod removal;

/// The 31st of December 9999
const FOREVER: Timestamp =
    Timestamp::UNIX_EPOCH.saturating_add(iso8601_timestamp::Duration::days(2_932_896));

/// Entitlement keys granted through `api.entitlements.grant_to_everyone`
/// Cached here because it is possible immutable data on a hot path.
/// This assumes the config will not change while running
/// (there is currently no mechanism for doing so, so this is a relatively safe bet).
async fn granted_to_everyone() -> &'static [EntitlementKey] {
    static GRANTED: OnceLock<Vec<EntitlementKey>> = OnceLock::new();
    if let Some(keys) = GRANTED.get() {
        return keys;
    }

    let config = config().await;
    let keys = config
        .api
        .entitlements
        .grant_to_everyone
        .iter()
        .filter_map(|id| {
            let key = EntitlementKey::from_id(id);
            if key.is_none() {
                log::warn!(
                    "Ignoring unknown entitlement {id} in api.entitlements.grant_to_everyone"
                );
            }
            key
        })
        .collect();

    GRANTED.get_or_init(|| keys)
}

auto_derived_partial!(
    /// # User
    pub struct User {
        /// Unique Id
        #[serde(rename = "_id")]
        pub id: String,
        /// Username
        pub username: String,
        /// Discriminator
        pub discriminator: String,
        /// Display name
        #[serde(skip_serializing_if = "Option::is_none")]
        pub display_name: Option<String>,
        /// User's pronouns
        #[serde(skip_serializing_if = "Option::is_none", default)]
        pub pronouns: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        /// Avatar attachment
        pub avatar: Option<File>,
        /// Relationships with other users
        #[serde(skip_serializing_if = "Option::is_none")]
        pub relations: Option<Vec<Relationship>>,

        /// Bitfield of user badges
        #[serde(skip_serializing_if = "Option::is_none")]
        pub badges: Option<i32>,
        /// User's current status
        #[serde(skip_serializing_if = "Option::is_none")]
        pub status: Option<UserStatus>,
        /// User's profile page
        #[serde(skip_serializing_if = "Option::is_none")]
        pub profile: Option<UserProfile>,

        /// Enum of user flags
        #[serde(skip_serializing_if = "Option::is_none")]
        pub flags: Option<i32>,
        /// Whether this user is privileged
        #[serde(skip_serializing_if = "crate::if_false", default)]
        pub privileged: bool,
        /// Bot information
        #[serde(skip_serializing_if = "Option::is_none")]
        pub bot: Option<BotInformation>,
        #[serde(skip_serializing_if = "Option::is_none")]
        pub ratelimit_overrides: Option<Vec<String>>,

        /// Time until user is unsuspended
        #[serde(skip_serializing_if = "Option::is_none")]
        pub suspended_until: Option<Timestamp>,
        /// Last acknowledged policy change
        pub last_acknowledged_policy_change: Timestamp,

        /// Entitlements granted by external issuers
        #[serde(skip_serializing_if = "Option::is_none", default)]
        pub entitlements: Option<Vec<Entitlement>>,

        /// What the badges that people earn are based on
        #[serde(skip_serializing_if = "Option::is_none", default)]
        pub stats: Option<UserStats>,
        /// Colours and effects
        #[serde(skip_serializing_if = "Option::is_none", default)]
        pub look: Option<UserLook>,
        /// Tag of a server that they wear
        #[serde(skip_serializing_if = "Option::is_none", default)]
        pub tag: Option<UserTag>,
        /// Who may get in touch with them
        #[serde(skip_serializing_if = "Option::is_none", default)]
        pub privacy: Option<UserPrivacy>,
    },
    "PartialUser"
);

auto_derived!(
    /// Optional fields on user object
    pub enum FieldsUser {
        Avatar,
        StatusText,
        StatusPresence,
        ProfileContent,
        ProfileBackground,
        DisplayName,
        Pronouns,
        Look,
        Tag,

        // internal fields
        Suspension,
        None,
    }

    /// Copy of the tag of a server, so that nobody has to look up the server
    pub struct UserTag {
        pub server: String,
        pub text: String,
        pub icon: String,
        pub colour: String,
        #[serde(default)]
        pub open: bool,
        /// Until when the server has Premium
        pub until: Timestamp,
    }

    /// What the badges that people earn are based on
    #[derive(Default)]
    #[serde(default)]
    pub struct UserStats {
        /// Their place among everyone who signed up, only kept for the first ones
        #[serde(skip_serializing_if = "Option::is_none")]
        pub number: Option<i64>,
        /// Messages sent
        pub messages: i64,
        /// Minutes in voice channels
        pub voice: i64,
        /// Minutes of screen sharing
        pub stream: i64,
        /// People who joined their first server through this user's invite
        pub invited: i64,
        /// Most members that one of their servers had
        pub members: i64,
        /// Whose invite this user joined their first server with
        #[serde(skip_serializing_if = "Option::is_none")]
        pub invited_by: Option<String>,
    }

    /// Who may send private messages to somebody without being their friend
    #[derive(Default)]
    pub enum MessagePrivacy {
        #[default]
        Friends,
        Mutual,
        Everyone,
    }

    /// Who may ask somebody to be their friend
    #[derive(Default)]
    pub enum RequestPrivacy {
        #[default]
        Everyone,
        Mutual,
        Nobody,
    }

    /// Who may get in touch with a user
    #[derive(Default)]
    #[serde(default)]
    pub struct UserPrivacy {
        pub messages: MessagePrivacy,
        pub requests: RequestPrivacy,
        /// People they wrote to first, who may answer them in any case
        #[serde(skip_serializing_if = "Vec::is_empty")]
        pub replies: Vec<String>,
    }

    /// Colours and effects of a user
    #[derive(Default)]
    #[serde(default)]
    pub struct UserLook {
        /// One or two colours, such as #ff6b5e
        pub colours: Vec<String>,
        /// Frame around the avatar
        #[serde(skip_serializing_if = "Option::is_none")]
        pub frame: Option<String>,
        /// Effect on the name
        #[serde(skip_serializing_if = "Option::is_none")]
        pub name: Option<String>,
        /// Font of the name
        #[serde(skip_serializing_if = "Option::is_none")]
        pub font: Option<String>,
        /// Animation on the profile
        #[serde(skip_serializing_if = "Option::is_none")]
        pub effect: Option<String>,
        /// Frame around the profile
        #[serde(skip_serializing_if = "Option::is_none")]
        pub border: Option<String>,
        /// Background in lists of people
        #[serde(skip_serializing_if = "Option::is_none")]
        pub plate: Option<String>,
    }

    /// Number in `UserStats`
    pub enum UserStat {
        Messages,
        Voice,
        Stream,
        Invited,
        Members,
    }

    /// User's relationship with another user (or themselves)
    pub enum RelationshipStatus {
        None,
        User,
        Friend,
        Outgoing,
        Incoming,
        Blocked,
        BlockedOther,
    }

    /// Relationship entry indicating current status with other user
    pub struct Relationship {
        #[serde(rename = "_id")]
        pub id: String,
        pub status: RelationshipStatus,
    }

    /// Entitlement granted to a user by an external issuer
    pub struct Entitlement {
        /// Entitlement key
        pub key: EntitlementKey,
        /// Time at which this entitlement stops granting access
        pub expires_at: Timestamp,
        /// Revision of this entitlement, only ever increases
        pub revision: i64,
        /// Name of the issuer that last set this entitlement
        pub source: String,
        /// Start of the holder's current streak of access
        pub since: Timestamp,
        /// Time at which this entitlement was last set
        pub updated_at: Timestamp,
    }

    /// Presence status
    pub enum Presence {
        /// User is online
        Online,
        /// User is not currently available
        Idle,
        /// User is focusing / will only receive mentions
        Focus,
        /// User is busy / will not receive any notifications
        Busy,
        /// User appears to be offline
        Invisible,
    }

    /// User's active status
    #[derive(Default)]
    pub struct UserStatus {
        /// Custom status text
        #[serde(skip_serializing_if = "Option::is_none")]
        pub text: Option<String>,
        /// Current presence option
        #[serde(skip_serializing_if = "Option::is_none")]
        pub presence: Option<Presence>,
    }

    /// User's profile
    #[derive(Default)]
    pub struct UserProfile {
        /// Text content on user's profile
        #[serde(skip_serializing_if = "Option::is_none")]
        pub content: Option<String>,
        /// Background visible on user's profile
        #[serde(skip_serializing_if = "Option::is_none")]
        pub background: Option<File>,
    }

    /// Bot information for if the user is a bot
    pub struct BotInformation {
        /// Id of the owner of this bot
        pub owner: String,
    }

    /// Enumeration providing a hint to the type of user we are handling
    pub enum UserHint {
        /// Could be either a user or a bot
        Any,
        /// Only match bots
        Bot,
        /// Only match users
        User,
    }
);

pub static DISCRIMINATOR_SEARCH_SPACE: Lazy<HashSet<String>> = Lazy::new(|| {
    let mut set = (2..9999)
        .map(|v| format!("{:0>4}", v))
        .collect::<HashSet<String>>();

    for discrim in [
        123, 1234, 1111, 2222, 3333, 4444, 5555, 6666, 7777, 8888, 9999, 1488,
    ] {
        set.remove(&format!("{:0>4}", discrim));
    }

    set.into_iter().collect()
});

static BLOCKED_USERNAME_PATTERNS: Lazy<Regex> = Lazy::new(|| {
    RegexBuilder::new("`{3}|(discord|guilded)\\.gg|themurphybot\\.com|https?:\\/\\/")
        .case_insensitive(true)
        .build()
        .unwrap()
});

/// Our name, also with repeated letters and ones that look alike
static OUR_NAME: Lazy<Regex> = Lazy::new(|| Regex::new("(m|rn|nn)+[uv]+r+p+h+").unwrap());

static USERNAME_CODEPOINT_REGEX: Lazy<Regex> = Lazy::new(|| {
    RegexBuilder::new("^(\\p{L}|[\\d_.-])+$")
        .case_insensitive(true)
        .build()
        .unwrap()
});

#[allow(clippy::derivable_impls)]
impl Default for User {
    fn default() -> Self {
        Self {
            id: Default::default(),
            username: Default::default(),
            discriminator: Default::default(),
            display_name: Default::default(),
            pronouns: Default::default(),
            avatar: Default::default(),
            relations: Default::default(),
            badges: Default::default(),
            status: Default::default(),
            profile: Default::default(),
            flags: Default::default(),
            privileged: Default::default(),
            bot: Default::default(),
            suspended_until: Default::default(),
            ratelimit_overrides: Default::default(),
            last_acknowledged_policy_change: Timestamp::UNIX_EPOCH,
            entitlements: Default::default(),
            stats: Default::default(),
            look: Default::default(),
            tag: Default::default(),
            privacy: Default::default(),
        }
    }
}

/// People who signed up after this many others get no place number
const NUMBERED_PEOPLE: i64 = 10_000;

/// How many of these steps have been reached
fn level(value: i64, steps: &[i64]) -> u32 {
    steps.iter().take_while(|&&step| value >= step).count() as u32
}

impl UserStat {
    /// Name of the field
    pub fn key(&self) -> &'static str {
        match self {
            UserStat::Messages => "messages",
            UserStat::Voice => "voice",
            UserStat::Stream => "stream",
            UserStat::Invited => "invited",
            UserStat::Members => "members",
        }
    }

    /// Whether the highest number counts and not the sum
    pub fn keeps_highest(&self) -> bool {
        matches!(self, UserStat::Members)
    }
}

#[allow(clippy::disallowed_methods)]
impl User {
    /// Create a new user
    pub async fn create<I, D>(
        db: &Database,
        username: String,
        account_id: I,
        data: D,
    ) -> Result<User>
    where
        I: Into<Option<String>>,
        D: Into<Option<PartialUser>>,
    {
        let new_username = User::sanitise_username(&username).await?;

        let mut user = User {
            id: account_id.into().unwrap_or_else(|| Ulid::new().to_string()),
            username: new_username.clone(),
            last_acknowledged_policy_change: Timestamp::now_utc(),
            ..Default::default()
        };

        if let Some(data) = data.into() {
            user.apply_options(data);
        }

        if user.may_look_official(db).await? {
            User::validate_username_format(&new_username)?;
        } else {
            User::validate_username(&new_username)?;
        }
        user.discriminator = User::find_discriminator(db, &new_username, None).await?;

        if user.bot.is_none() {
            let number = db.count_people().await? + 1;
            if number <= NUMBERED_PEOPLE {
                user.stats.get_or_insert_with(Default::default).number = Some(number);
            }
        }

        db.insert_user(&user).await?;
        Ok(user)
    }

    /// Fetch the official system account, creating it if it doesn't exist yet
    pub async fn fetch_or_create_system(db: &Database) -> Result<User> {
        if let Ok(user) = db.fetch_user(SYSTEM_USER_ID).await {
            return Ok(user);
        }

        let user = User {
            id: SYSTEM_USER_ID.to_string(),
            username: "Murphy".to_string(),
            discriminator: "0000".to_string(),
            last_acknowledged_policy_change: Timestamp::now_utc(),
            ..Default::default()
        };

        match db.insert_user(&user).await {
            Ok(()) => Ok(user),
            // Another node may have created it concurrently
            Err(_) => db.fetch_user(SYSTEM_USER_ID).await,
        }
    }

    /// Send a direct message to this user from the official system account
    pub async fn send_system_dm(
        &self,
        db: &Database,
        amqp: &AMQP,
        content: String,
    ) -> Result<Message> {
        let system = User::fetch_or_create_system(db).await?;
        let channel = Channel::create_dm(db, &system, self).await?;

        let model_user = system.clone().into_known_static(false).await;

        let mut message = Message {
            id: Ulid::new().to_string(),
            channel: channel.id().to_string(),
            author: system.id.clone(),
            content: Some(content),
            ..Default::default()
        };

        message
            .send(
                db,
                amqp,
                Some(model_user),
                None,
                &channel,
                false,
            )
            .await?;

        Ok(message)
    }

    /// Whether this person belongs to the Murphy team
    pub fn is_team(&self) -> bool {
        const TEAM: i32 = UserBadges::Developer as i32
            | UserBadges::Founder as i32
            | UserBadges::PlatformModeration as i32;

        self.privileged || self.badges.unwrap_or_default() & TEAM != 0
    }

    /// Find a user and session ID from a given token and hint
    #[async_recursion]
    pub async fn from_token(db: &Database, token: &str, hint: UserHint) -> Result<(User, String)> {
        match hint {
            UserHint::Bot => Ok((
                db.fetch_user(
                    &db.fetch_bot_by_token(token)
                        .await
                        .map_err(|_| create_error!(InvalidSession))?
                        .id,
                )
                .await?,
                String::new(),
            )),
            UserHint::User => {
                let session = db.fetch_session_by_token(token).await?;
                Ok((db.fetch_user(&session.user_id).await?, session.id))
            }
            UserHint::Any => {
                if let Ok(result) = User::from_token(db, token, UserHint::User).await {
                    Ok(result)
                } else {
                    User::from_token(db, token, UserHint::Bot).await
                }
            }
        }
    }

    /// Helper function to fetch many users as a mutually connected user
    /// (while optimising the online ID query)
    pub async fn fetch_many_ids_as_mutuals(
        db: &Database,
        perspective: &User,
        ids: &[String],
    ) -> Result<Vec<v0::User>> {
        let online_ids = filter_online(ids).await;

        Ok(
            join_all(db.fetch_users(ids).await?.into_iter().map(|user| async {
                let is_online = online_ids.contains(&user.id);
                user.into_known(perspective, is_online).await
            }))
            .await,
        )
    }

    /// Update user data
    pub async fn update(
        &mut self,
        db: &Database,
        partial: PartialUser,
        remove: Vec<FieldsUser>,
    ) -> Result<()> {
        for field in &remove {
            self.remove_field(field);
        }

        self.apply_options(partial.clone());
        db.update_user(&self.id, &partial, remove.clone()).await?;

        EventV1::UserUpdate {
            id: self.id.clone(),
            data: partial.into(),
            clear: remove.into_iter().map(|v| v.into()).collect(),
            event_id: Some(Ulid::new().to_string()),
        }
        .p(self.id.clone())
        .await;

        Ok(())
    }

    /// Remove a field from User object
    pub fn remove_field(&mut self, field: &FieldsUser) {
        match field {
            FieldsUser::Avatar => self.avatar = None,
            FieldsUser::StatusText => {
                if let Some(x) = self.status.as_mut() {
                    x.text = None;
                }
            }
            FieldsUser::StatusPresence => {
                if let Some(x) = self.status.as_mut() {
                    x.presence = None;
                }
            }
            FieldsUser::ProfileContent => {
                if let Some(x) = self.profile.as_mut() {
                    x.content = None;
                }
            }
            FieldsUser::ProfileBackground => {
                if let Some(x) = self.profile.as_mut() {
                    x.background = None;
                }
            }
            FieldsUser::DisplayName => self.display_name = None,
            FieldsUser::Pronouns => self.pronouns = None,
            FieldsUser::Look => self.look = None,
            FieldsUser::Tag => self.tag = None,
            FieldsUser::Suspension => self.suspended_until = None,
            FieldsUser::None => {}
        }
    }

}

#[cfg(test)]
mod tests;
