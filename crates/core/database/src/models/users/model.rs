use std::{collections::HashSet, str::FromStr, sync::OnceLock, time::Duration};

use crate::{
    AMQP, Channel, Database, File, Message, RatelimitEvent,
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

        // internal fields
        Suspension,
        None,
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

impl UserLook {
    const FRAMES: &'static [&'static str] = &[
        "blossom", "wings", "crown", "cat", "halo", "flame", "frost", "neon",
    ];
    const NAMES: &'static [&'static str] =
        &["solid", "gradient", "shine", "glow", "neon", "toon"];
    const FONTS: &'static [&'static str] =
        &["wide", "tech", "script", "comic", "classic", "pixel"];
    const EFFECTS: &'static [&'static str] = &["snow", "embers", "stars", "petals", "rain"];
    const BORDERS: &'static [&'static str] = &["vines", "frost", "gold", "circuit", "flames"];
    const PLATES: &'static [&'static str] = &["aurora", "night", "sunset", "waves", "grid"];

    /// Whether every part of this is something the apps can show
    pub fn is_valid(&self) -> bool {
        self.colours.len() <= 2
            && self.colours.iter().all(|colour| {
                colour.len() == 7
                    && colour.starts_with('#')
                    && colour[1..].bytes().all(|byte| byte.is_ascii_hexdigit())
            })
            && [
                (&self.frame, Self::FRAMES),
                (&self.name, Self::NAMES),
                (&self.font, Self::FONTS),
                (&self.effect, Self::EFFECTS),
                (&self.border, Self::BORDERS),
                (&self.plate, Self::PLATES),
            ]
            .iter()
            .all(|(chosen, known)| {
                chosen
                    .as_ref()
                    .is_none_or(|chosen| known.contains(&chosen.as_str()))
            })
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
        User::validate_username(&new_username)?;

        let mut user = User {
            id: account_id.into().unwrap_or_else(|| Ulid::new().to_string()),
            discriminator: User::find_discriminator(db, &new_username, None).await?,
            username: new_username.clone(),
            last_acknowledged_policy_change: Timestamp::now_utc(),
            ..Default::default()
        };

        if let Some(data) = data.into() {
            user.apply_options(data);
        }

        if user.bot.is_none() {
            let number = db.count_people().await? + 1;
            if number <= NUMBERED_PEOPLE {
                user.stats.get_or_insert_with(Default::default).number = Some(number);
            }
        }

        db.insert_user(&user).await?;
        Ok(user)
    }

    /// Badges this user has earned, see `level` for how they grow
    pub async fn awards(&self) -> Vec<v0::UserAward> {
        if self.bot.is_some() || self.id == SYSTEM_USER_ID {
            return vec![];
        }

        let stats = self.stats.clone().unwrap_or_default();
        let now = Timestamp::now_utc();
        let days = |since: Timestamp| now.duration_since(since).whole_days();

        let age = Ulid::from_str(&self.id)
            .map(|id| days(id.datetime().into()))
            .unwrap_or_default();
        let pioneer = stats
            .number
            .map(|number| 3 - level(number - 1, &[100, 1_000, NUMBERED_PEOPLE]))
            .unwrap_or_default();
        let premium = self
            .active_entitlements()
            .await
            .into_iter()
            .find(|entitlement| entitlement.key == EntitlementKey::UpcomingSubscription)
            .map(|entitlement| level(days(entitlement.since), &[0, 90, 180, 365, 730, 1_095]))
            .unwrap_or_default();

        [
            ("pioneer", pioneer),
            ("premium", premium),
            (
                "age",
                level(age, &[30, 182, 365, 730, 1_095, 1_460, 1_825, 2_555, 3_650]),
            ),
            (
                "messages",
                level(
                    stats.messages,
                    &[100, 1_000, 5_000, 10_000, 50_000, 100_000],
                ),
            ),
            (
                "voice",
                level(stats.voice / 60, &[1, 10, 50, 100, 500, 1_000]),
            ),
            ("stream", level(stats.stream / 60, &[1, 10, 50, 100, 500])),
            ("invited", level(stats.invited, &[1, 5, 10, 25, 50, 100])),
            (
                "community",
                level(stats.members, &[10, 50, 100, 500, 1_000, 10_000]),
            ),
        ]
        .into_iter()
        .filter(|(_, level)| *level > 0)
        .map(|(id, level)| v0::UserAward {
            id: id.to_string(),
            level,
        })
        .collect()
    }

    /// Colours and effects, which are part of Murphy Premium
    pub async fn active_look(&self) -> Option<v0::UserLook> {
        if self.look.is_some() && self.has_premium().await {
            self.look.clone().map(Into::into)
        } else {
            None
        }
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

    /// Get limits for this user
    pub async fn limits(&self) -> FeaturesLimits {
        let config = config().await;
        if self.has_premium().await {
            return config.features.limits.premium;
        }

        if ulid::Ulid::from_str(&self.id)
            .expect("`ulid`")
            .datetime()
            .elapsed()
            .expect("time went backwards")
            <= Duration::from_secs(3600u64 * config.features.limits.global.new_user_hours as u64)
        {
            config.features.limits.new_user
        } else {
            config.features.limits.default
        }
    }

    /// Entitlements this user currently holds
    ///
    /// Includes entitlements granted to everyone through the config,
    /// unless one with the same key is stored on the user,
    /// in which case db takes precedence.
    pub async fn active_entitlements(&self) -> Vec<Entitlement> {
        let now = Timestamp::now_utc();
        let mut active: Vec<Entitlement> = self
            .entitlements
            .iter()
            .flatten()
            .filter(|entitlement| entitlement.expires_at > now)
            .cloned()
            .collect();

        for &key in granted_to_everyone().await {
            if active.iter().any(|entitlement| entitlement.key == key) {
                continue;
            }

            let created_at: Timestamp = Ulid::from_str(&self.id)
                .map(|id| id.datetime().into())
                .unwrap_or(Timestamp::UNIX_EPOCH);

            active.push(Entitlement {
                key,
                expires_at: FOREVER,
                revision: 0,
                source: "config".to_string(),
                since: created_at,
                updated_at: created_at,
            });
        }

        active
    }

    /// Whether this is one of the first 100 people who signed up
    pub fn is_pioneer(&self) -> bool {
        self.stats
            .as_ref()
            .and_then(|stats| stats.number)
            .is_some_and(|number| number <= 100)
    }

    /// Check whether this user has Murphy Premium right now
    pub async fn has_premium(&self) -> bool {
        self.has_entitlement(EntitlementKey::UpcomingSubscription)
            .await
    }

    /// When Murphy Premium ends, if this user has it
    pub async fn premium_until(&self) -> Option<Timestamp> {
        self.active_entitlements()
            .await
            .into_iter()
            .find(|entitlement| entitlement.key == EntitlementKey::UpcomingSubscription)
            .map(|entitlement| entitlement.expires_at)
    }

    /// Check whether this user currently holds an entitlement
    pub async fn has_entitlement(&self, key: EntitlementKey) -> bool {
        if granted_to_everyone().await.contains(&key) {
            return true;
        }

        let now = Timestamp::now_utc();
        self.entitlements
            .iter()
            .flatten()
            .any(|entitlement| entitlement.key == key && entitlement.expires_at > now)
    }

    /// Get the relationship with another user
    pub fn relationship_with(&self, user_b: &str) -> RelationshipStatus {
        if self.id == user_b {
            return RelationshipStatus::User;
        }

        if let Some(relations) = &self.relations {
            if let Some(relationship) = relations.iter().find(|x| x.id == user_b) {
                return relationship.status.clone();
            }
        }

        RelationshipStatus::None
    }

    pub fn is_friends_with(&self, user_b: &str) -> bool {
        matches!(
            self.relationship_with(user_b),
            RelationshipStatus::Friend | RelationshipStatus::User
        )
    }

    /// Check whether two users have a mutual connection
    ///
    /// This will check if user and user_b share a server or a group.
    pub async fn has_mutual_connection(&self, db: &Database, user_b: &str) -> Result<bool> {
        Ok(!db
            .fetch_mutual_server_ids(&self.id, user_b)
            .await?
            .is_empty()
            || !db
                .fetch_mutual_channel_ids(&self.id, user_b)
                .await?
                .is_empty())
    }

    /// Check if this user can acquire another server
    pub async fn can_acquire_server(&self, db: &Database) -> Result<()> {
        if db.fetch_server_count(&self.id).await? <= self.limits().await.servers {
            Ok(())
        } else {
            Err(create_error!(TooManyServers {
                max: self.limits().await.servers
            }))
        }
    }

    /// Validate a username
    ///
    /// This will check if the username is a blocked name or contains a blocked pattern.
    fn validate_username(username: &str) -> Result<()> {
        if !USERNAME_CODEPOINT_REGEX.is_match(username)
            || !validator::validate_length(username, Some(2), Some(32), None)
        {
            return Err(create_error!(InvalidUsername));
        }

        if User::looks_official(username) || BLOCKED_USERNAME_PATTERNS.is_match(username)
        {
            return Err(create_error!(InvalidUsername));
        }

        Ok(())
    }

    /// Whether a name could make people think that it belongs to us
    ///
    /// Compares only the letters, so `m@urphy`, `mur.phy`, `mur1phy` and
    /// letters from other alphabets that look the same don't get around it.
    pub fn looks_official(name: &str) -> bool {
        const OFFICIAL: &[&str] = &[
            "admin",
            "administrator",
            "moderator",
            "official",
            "staff",
            "support",
            "system",
        ];

        // signs first, because some of them would turn into letters below
        let name: String = name.chars().filter(|c| c.is_alphanumeric()).collect();
        let name = match decancer::cure(&name, decancer::Options::default()) {
            Ok(cured) => cured.to_string(),
            Err(_) => name,
        }
        .to_lowercase();

        let letters: String = name.chars().filter(|c| c.is_alphabetic()).collect();
        OFFICIAL.contains(&letters.as_str())
            || [&name, &letters]
                .iter()
                .any(|name| OUR_NAME.is_match(name))
    }

    /// Whether this person belongs to the Murphy team
    pub fn is_team(&self) -> bool {
        const TEAM: i32 = UserBadges::Developer as i32
            | UserBadges::Founder as i32
            | UserBadges::PlatformModeration as i32;

        self.privileged || self.badges.unwrap_or_default() & TEAM != 0
    }

    /// Whether nobody uses this name yet, ignoring the number that follows it
    pub async fn is_username_free(db: &Database, username: &str) -> Result<bool> {
        let username = User::sanitise_username(username).await?;
        User::validate_username(&username)?;

        Ok(db.fetch_discriminators_in_use(&username).await?.is_empty())
    }

    /// Find up to five free names similar to the given one
    pub async fn suggest_usernames(db: &Database, username: &str) -> Result<Vec<String>> {
        let base: String = User::sanitise_username(username)
            .await?
            .chars()
            .take(24)
            .collect();

        let mut suggestions: Vec<String> = Vec::new();
        for attempt in 0..20 {
            let number = rand::random::<u32>();
            let name = match attempt {
                0 => format!("{base}_"),
                1 => format!("its.{base}"),
                2 => format!("{base}.chat"),
                3 | 4 => format!("{base}{}", 10 + number % 90),
                _ => format!("{base}{}", 1000 + number % 9000),
            };

            if !suggestions.contains(&name)
                && User::is_username_free(db, &name).await.unwrap_or(false)
            {
                suggestions.push(name);
            }

            if suggestions.len() == 5 {
                break;
            }
        }

        Ok(suggestions)
    }

    /// Sanitise a username
    ///
    /// This will clean up Unicode homoglyphs and pad to the min username length with underscores.
    async fn sanitise_username(username: &str) -> Result<String> {
        let options = decancer::Options::default().retain_capitalization();
        let mut username = decancer::cure(username, options)
            .map_err(|_| create_error!(InvalidUsername))?
            .to_string();

        let config = murphy_config::config().await;
        let username_length_diff = config
            .api
            .users
            .min_username_length
            .saturating_sub(username.len());
        if username_length_diff > 0 {
            username.push_str(&"_".repeat(username_length_diff))
        }

        Ok(username)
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

    /// Find a free discriminator for a given username
    pub async fn find_discriminator(
        db: &Database,
        username: &str,
        preferred: Option<(String, String)>,
    ) -> Result<String> {
        let search_space: &HashSet<String> = &DISCRIMINATOR_SEARCH_SPACE;
        let used_discriminators: HashSet<String> = db
            .fetch_discriminators_in_use(username)
            .await?
            .into_iter()
            .collect();

        let available_discriminators: Vec<&String> =
            search_space.difference(&used_discriminators).collect();

        if available_discriminators.is_empty() {
            return Err(create_error!(UsernameTaken));
        }

        if let Some((preferred, target_id)) = preferred {
            if available_discriminators.contains(&&preferred) {
                return Ok(preferred);
            } else {
                if db
                    .has_ratelimited(
                        &target_id,
                        crate::RatelimitEventType::DiscriminatorChange,
                        Duration::from_secs(60 * 60 * 24),
                        1,
                    )
                    .await?
                {
                    return Err(create_error!(DiscriminatorChangeRatelimited));
                }

                RatelimitEvent::create(
                    db,
                    target_id,
                    crate::RatelimitEventType::DiscriminatorChange,
                )
                .await?;
            }
        }

        let mut rng = rand::thread_rng();
        Ok(available_discriminators
            .choose(&mut rng)
            .expect("we can assert this has an element")
            .to_string())
    }

    /// Update a user's username
    pub async fn update_username(&mut self, db: &Database, username: String) -> Result<()> {
        let new_username = User::sanitise_username(&username).await?;
        User::validate_username(&new_username)?;

        if self.username.to_lowercase() == new_username.to_lowercase() {
            self.update(
                db,
                PartialUser {
                    username: Some(new_username),
                    ..Default::default()
                },
                vec![],
            )
            .await
        } else {
            self.update(
                db,
                PartialUser {
                    discriminator: Some(
                        User::find_discriminator(
                            db,
                            &new_username,
                            Some((self.discriminator.to_string(), self.id.clone())),
                        )
                        .await?,
                    ),
                    username: Some(new_username),
                    ..Default::default()
                },
                vec![],
            )
            .await
        }
    }

    /// Set a relationship to another user
    pub async fn set_relationship(
        &mut self,
        db: &Database,
        user_b: &User,
        status: RelationshipStatus,
    ) -> Result<()> {
        db.set_relationship(&self.id, &user_b.id, &status).await?;

        if let RelationshipStatus::None | RelationshipStatus::User = status {
            if let Some(relations) = &mut self.relations {
                relations.retain(|relation| relation.id != user_b.id);
            }
        } else {
            let relation = Relationship {
                id: user_b.id.to_string(),
                status,
            };

            if let Some(relations) = &mut self.relations {
                relations.retain(|relation| relation.id != user_b.id);
                relations.push(relation);
            } else {
                self.relations = Some(vec![relation]);
            }
        }

        Ok(())
    }

    /// Apply a certain relationship between two users
    pub async fn apply_relationship(
        &mut self,
        db: &Database,
        target: &mut User,
        local: RelationshipStatus,
        remote: RelationshipStatus,
    ) -> Result<()> {
        target.set_relationship(db, self, remote).await?;
        self.set_relationship(db, target, local).await?;

        EventV1::UserRelationship {
            id: target.id.clone(),
            user: self.clone().into(db, Some(&*target)).await,
        }
        .p(target.id.clone())
        .await;

        EventV1::UserRelationship {
            id: self.id.clone(),
            user: target.clone().into(db, Some(&*self)).await,
        }
        .p(self.id.clone())
        .await;

        Ok(())
    }

    /// Add another user as a friend
    pub async fn add_friend(
        &mut self,
        db: &Database,
        amqp: &AMQP,
        target: &mut User,
    ) -> Result<()> {
        if target.id == SYSTEM_USER_ID {
            return Err(create_error!(InvalidOperation));
        }

        match self.relationship_with(&target.id) {
            RelationshipStatus::User => Err(create_error!(NoEffect)),
            RelationshipStatus::Friend => Err(create_error!(AlreadyFriends)),
            RelationshipStatus::Outgoing => Err(create_error!(AlreadySentRequest)),
            RelationshipStatus::Blocked => Err(create_error!(Blocked)),
            RelationshipStatus::BlockedOther => Err(create_error!(BlockedByOther)),
            RelationshipStatus::Incoming => {
                // Accept incoming friend request
                _ = amqp.friend_request_accepted(self, target).await;

                self.apply_relationship(
                    db,
                    target,
                    RelationshipStatus::Friend,
                    RelationshipStatus::Friend,
                )
                .await
            }
            RelationshipStatus::None => {
                // Get this user's current count of outgoing friend requests
                let count = self
                    .relations
                    .as_ref()
                    .map(|relations| {
                        relations
                            .iter()
                            .filter(|r| matches!(r.status, RelationshipStatus::Outgoing))
                            .count()
                    })
                    .unwrap_or_default();

                // If we're over the limit, don't allow creating more requests
                if count >= self.limits().await.outgoing_friend_requests {
                    return Err(create_error!(TooManyPendingFriendRequests {
                        max: self.limits().await.outgoing_friend_requests
                    }));
                }

                _ = amqp.friend_request_received(target, self).await;

                // Send the friend request
                self.apply_relationship(
                    db,
                    target,
                    RelationshipStatus::Outgoing,
                    RelationshipStatus::Incoming,
                )
                .await
            }
        }
    }

    /// Remove another user as a friend
    pub async fn remove_friend(&mut self, db: &Database, target: &mut User) -> Result<()> {
        match self.relationship_with(&target.id) {
            RelationshipStatus::Friend
            | RelationshipStatus::Outgoing
            | RelationshipStatus::Incoming => {
                self.apply_relationship(
                    db,
                    target,
                    RelationshipStatus::None,
                    RelationshipStatus::None,
                )
                .await
            }
            _ => Err(create_error!(NoEffect)),
        }
    }

    /// Block another user
    pub async fn block_user(&mut self, db: &Database, target: &mut User) -> Result<()> {
        if target.id == SYSTEM_USER_ID {
            return Err(create_error!(InvalidOperation));
        }

        match self.relationship_with(&target.id) {
            RelationshipStatus::User | RelationshipStatus::Blocked => Err(create_error!(NoEffect)),
            RelationshipStatus::BlockedOther => {
                self.apply_relationship(
                    db,
                    target,
                    RelationshipStatus::Blocked,
                    RelationshipStatus::Blocked,
                )
                .await
            }
            RelationshipStatus::None
            | RelationshipStatus::Friend
            | RelationshipStatus::Incoming
            | RelationshipStatus::Outgoing => {
                self.apply_relationship(
                    db,
                    target,
                    RelationshipStatus::Blocked,
                    RelationshipStatus::BlockedOther,
                )
                .await
            }
        }
    }

    /// Unblock another user
    pub async fn unblock_user(&mut self, db: &Database, target: &mut User) -> Result<()> {
        match self.relationship_with(&target.id) {
            RelationshipStatus::Blocked => match target.relationship_with(&self.id) {
                RelationshipStatus::Blocked => {
                    self.apply_relationship(
                        db,
                        target,
                        RelationshipStatus::BlockedOther,
                        RelationshipStatus::Blocked,
                    )
                    .await
                }
                RelationshipStatus::BlockedOther => {
                    self.apply_relationship(
                        db,
                        target,
                        RelationshipStatus::None,
                        RelationshipStatus::None,
                    )
                    .await
                }
                _ => Err(create_error!(InternalError)),
            },
            _ => Err(create_error!(NoEffect)),
        }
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
            FieldsUser::Suspension => self.suspended_until = None,
            FieldsUser::None => {}
        }
    }

    /// Suspend the user
    ///
    /// - If a duration is specified, the user will be automatically unsuspended after the given time.
    /// - If a reason is specified, an email will be sent.
    pub async fn suspend(
        &mut self,
        db: &Database,
        duration_days: Option<usize>,
        reason: Option<Vec<String>>,
    ) -> Result<()> {
        let mut account = db.fetch_account(&self.id).await?;

        account.disable(db).await?;

        account.delete_all_sessions(db, None).await?;

        let suspended_until = duration_days.and_then(|dur| {
            Timestamp::now_utc().checked_add(iso8601_timestamp::Duration::days(dur as i64))
        });

        self.update(
            db,
            PartialUser {
                flags: Some(UserFlags::SuspendedUntil as i32),
                suspended_until,
                ..Default::default()
            },
            vec![],
        )
        .await?;

        crate::amqp::publish_account_event(v0::AccountEvent::Suspended {
            user_id: self.id.clone(),
            until: suspended_until,
        })
        .await;

        if let Some(reason) = reason {
            let config = config().await;

            if !config.api.smtp.host.is_empty() {
                let templates = email_templates().await;

                send_email(
                    &config.api.smtp,
                    account.email.clone(),
                    &templates.suspension,
                    json!({
                        "email": account.email,
                        "list": reason.join(", "),
                        "duration": duration_days,
                        "duration_display": if duration_days.is_some() {
                            "block"
                        } else {
                            "none"
                        }
                    }),
                )
                .map_err(|_| create_error!(InternalError))?;
            }
        }

        Ok(())
    }

    /// Unsuspend the user
    pub async fn unsuspend(&mut self, db: &Database) -> Result<()> {
        self.update(
            db,
            PartialUser {
                flags: Some(0),
                suspended_until: None,
                ..Default::default()
            },
            vec![],
        )
        .await?;

        unimplemented!()
    }

    /// Permanently ban the user
    ///
    /// - If a reason is specified, an email will be sent.
    pub async fn ban(&mut self, _db: &Database, _reason: Option<String>) -> Result<()> {
        // Send ban email (if reason provided)
        unimplemented!()
    }

    /// Mark as deleted
    pub async fn mark_deleted(&mut self, db: &Database) -> Result<()> {
        self.update(
            db,
            PartialUser {
                username: Some(format!("Deleted User {}", self.id)),
                discriminator: Some("0000".to_string()),
                flags: Some(2),
                relations: Some(Vec::new()),
                ..Default::default()
            },
            vec![
                FieldsUser::Avatar,
                FieldsUser::StatusText,
                FieldsUser::StatusPresence,
                FieldsUser::ProfileContent,
                FieldsUser::ProfileBackground,
                FieldsUser::Suspension,
            ],
        )
        .await
    }

    /// Gets the user's badges along with calculating any dynamic badges
    pub async fn get_badges(&self) -> u32 {
        let config = config().await;
        let mut badges = self.badges.unwrap_or_default() as u32;
        if self.has_premium().await {
            badges |= UserBadges::ActiveSupporter as u32;
        }

        if let Some(cutoff) = config.api.users.early_adopter_cutoff
            && self.id != SYSTEM_USER_ID
            && Ulid::from_string(&self.id).unwrap().timestamp_ms() < cutoff
        {
            return badges + UserBadges::EarlyAdopter as u32;
        };

        badges
    }

    /// Removes all relationships which include the user
    pub async fn clear_relationships(&self, db: &Database) -> Result<()> {
        let user_ids = self
            .relations
            .iter()
            .flatten()
            .map(|relation| relation.id.clone())
            .collect();

        db.clear_user_relationships(&self.id, user_ids).await
    }

    /// Removes user from all joined groups
    pub async fn remove_from_all_groups(&self, db: &Database) -> Result<()> {
        let mut generator = db.find_group_message_channels(&self.id).await?;

        while let Some(groups) = generator.next_n(100).await? {
            let ids = groups
                .into_iter()
                .map(|channel| channel.id().to_string())
                .collect();

            db.remove_user_from_groups(ids, &self.id).await?;
        }

        Ok(())
    }

    /// Deletes the user along with:
    /// - deletes owned bots, servers and messages
    /// - removes user from all groups
    /// - clears relationships
    pub async fn delete(&mut self, db: &Database) -> Result<()> {
        for bot in db.fetch_bots_by_user(&self.id).await? {
            bot.delete(db).await?;
        }

        for server in db.fetch_owned_servers(&self.id).await? {
            server.delete(db).await?;
        }

        self.remove_from_all_groups(db).await?;
        db.clear_memberships(&self.id).await?;
        self.clear_relationships(db).await?;
        db.delete_messages_by_user(&self.id).await?;
        self.mark_deleted(db).await?;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::User;

    #[test]
    fn username_validation_blocked_names() {
        let username_admin = "Admin";
        let username_murphy = "Murphy";
        let username_murphychat = "MurphyChat";
        let username_allowed = "Allowed";

        assert!(User::validate_username(username_admin).is_err());
        assert!(User::validate_username(username_murphy).is_err());
        assert!(User::validate_username(username_murphychat).is_err());
        assert!(User::validate_username(username_allowed).is_ok());
    }

    #[test]
    fn username_validation_blocked_patterns() {
        let username_grave = "```_test";
        let username_discord = "discord.gg_test";
        let username_guilded = "guilded.gg_test";
        let username_murphy = "themurphybot.com_test";
        let username_http = "http://_test";
        let username_https = "https://_test";

        assert!(User::validate_username(username_grave).is_err());
        assert!(User::validate_username(username_discord).is_err());
        assert!(User::validate_username(username_guilded).is_err());
        assert!(User::validate_username(username_murphy).is_err());
        assert!(User::validate_username(username_http).is_err());
        assert!(User::validate_username(username_https).is_err());
    }

    #[tokio::test]
    async fn username_sanitisation_clean() {
        let username_clean = "Test";

        let username_clean_sanitised = User::sanitise_username(username_clean).await;

        assert!(username_clean_sanitised.is_ok());
        assert_eq!(username_clean, username_clean_sanitised.unwrap());
    }

    #[tokio::test]
    async fn username_sanitisation_homoglyphs() {
        let username_homoglyphs = "𝔽𝕌Ňℕｙ";

        let username_homoglyphs_sanitised =
            User::sanitise_username(username_homoglyphs).await.unwrap();

        assert_ne!(username_homoglyphs, username_homoglyphs_sanitised);
        assert_eq!("funny", username_homoglyphs_sanitised);
    }

    #[tokio::test]
    async fn username_sanitisation_padding() {
        let username_padding = "a";

        let username = User::sanitise_username(username_padding).await.unwrap();

        assert_eq!("a_", username);
    }

    #[test]
    fn nobody_can_pretend_to_be_us() {
        for name in [
            "murphy",
            "Murphy Support",
            "murphy.chat",
            "xXmurphyXx",
            "m@urphy",
            "m.u.r_p-h.y",
            "mur1phy",
            "muuurrrphy",
            "rnurphy",
            "mvrphy",
            "murph¥",
            "ｍｕｒｐｈｙ",
            "мurрhу",
            "mur\u{200b}phy",
            "𝓂𝓊𝓇𝓅𝒽𝓎",
            "Admin",
            "s.u.p.p.o.r.t",
        ] {
            assert!(User::looks_official(name), "{name}");
        }

        for name in [
            "neverawake_ghost",
            "smurf",
            "murmur",
            "morphy",
            "supporter",
            "Zażółć",
            "日本語",
            "",
        ] {
            assert!(!User::looks_official(name), "{name}");
        }
    }

    #[tokio::test]
    async fn create_user() {
        use lapin::{ExchangeKind, options::ExchangeDeclareOptions, types::FieldTable};
        use murphy_result::Result;

        database_test!(|db| async move {
            let mut created_clean = User::create(&db, "Test".to_string(), None, None)
                .await
                .unwrap();

            assert_eq!("Test", created_clean.username);

            created_clean
                .update_username(&db, "Test2".to_string())
                .await
                .unwrap();

            assert_eq!("Test2", created_clean.username);

            let created_invalid_result: Result<_> =
                User::create(&db, "murphy.chat".to_string(), None, None).await;

            assert!(created_invalid_result.is_err());

            let mut updated_invalid = User::create(&db, "Test".to_string(), None, None)
                .await
                .unwrap();

            let updated_invalid_update_result = updated_invalid
                .update_username(&db, "http://test".to_string())
                .await;

            assert!(updated_invalid_update_result.is_err());
        });
    }

    #[tokio::test]
    async fn remove_profile_background() {
        use crate::{FieldsUser, File, Metadata, PartialUser, UserProfile};
        use lapin::{ExchangeKind, options::ExchangeDeclareOptions, types::FieldTable};

        database_test!(|db| async move {
            let mut user = User::create(&db, "Test".to_string(), None, None)
                .await
                .unwrap();

            let background = File {
                id: "banner_id".to_string(),
                tag: "banners".to_string(),
                filename: "banner.png".to_string(),
                hash: None,
                uploaded_at: None,
                uploader_id: Some(user.id.clone()),
                used_for: None,
                deleted: None,
                reported: None,
                metadata: Metadata::Image {
                    width: 100,
                    height: 100,
                    thumbhash: None,
                    animated: None,
                },
                content_type: "image/png".to_string(),
                size: 1,
                message_id: None,
                user_id: None,
                server_id: None,
                object_id: None,
            };

            user.update(
                &db,
                PartialUser {
                    profile: Some(UserProfile {
                        background: Some(background),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                vec![],
            )
            .await
            .unwrap();

            assert!(user.profile.as_ref().unwrap().background.is_some());

            // Removing the banner without any other field changes used to
            // send MongoDB an empty $set, which it rejects outright.
            user.update(
                &db,
                PartialUser::default(),
                vec![FieldsUser::ProfileBackground],
            )
            .await
            .unwrap();

            assert!(user.profile.as_ref().unwrap().background.is_none());
        });
    }
}
