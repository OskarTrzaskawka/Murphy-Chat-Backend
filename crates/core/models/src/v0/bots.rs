use super::{File, User};

#[cfg(feature = "validator")]
use validator::Validate;

#[cfg(feature = "rocket")]
use rocket::FromForm;

auto_derived!(
    /// Bot
    #[derive(Default)]
    pub struct Bot {
        /// Bot Id
        #[cfg_attr(feature = "serde", serde(rename = "_id"))]
        pub id: String,

        /// User Id of the bot owner
        #[cfg_attr(feature = "serde", serde(rename = "owner"))]
        pub owner_id: String,
        /// Token used to authenticate requests for this bot
        pub token: String,
        /// Whether the bot is public
        /// (may be invited by anyone)
        pub public: bool,
        /// The permissions the bot will ask to have upon being invited to a server,
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        pub default_permissions: Option<i64>,

        /// Whether to enable analytics
        #[cfg_attr(
            feature = "serde",
            serde(skip_serializing_if = "crate::if_false", default)
        )]
        pub analytics: bool,
        /// Whether this bot should be publicly discoverable
        #[cfg_attr(
            feature = "serde",
            serde(skip_serializing_if = "crate::if_false", default)
        )]
        pub discoverable: bool,
        /// Reserved; URL for handling interactions
        #[cfg_attr(
            feature = "serde",
            serde(skip_serializing_if = "String::is_empty", default)
        )]
        pub interactions_url: String,
        /// URL for terms of service
        #[cfg_attr(
            feature = "serde",
            serde(skip_serializing_if = "String::is_empty", default)
        )]
        pub terms_of_service_url: String,
        /// URL for privacy policy
        #[cfg_attr(
            feature = "serde",
            serde(skip_serializing_if = "String::is_empty", default)
        )]
        pub privacy_policy_url: String,

        /// Enum of bot flags
        #[cfg_attr(
            feature = "serde",
            serde(skip_serializing_if = "crate::if_zero_u32", default)
        )]
        pub flags: u32,

        /// How this bot appears in the public list
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        pub listing: Option<BotListing>,
    }

    /// What a bot in the public list does
    #[derive(Copy, Hash)]
    pub enum BotCategory {
        Moderation,
        Music,
        Fun,
        Games,
        Utility,
        Social,
        Other,
    }

    /// How a bot appears in the public list
    #[cfg_attr(feature = "validator", derive(Validate))]
    pub struct BotListing {
        /// What it does
        pub category: BotCategory,
        /// What it is for, in one or two sentences
        #[cfg_attr(feature = "validator", validate(length(min = 30, max = 200)))]
        pub description: String,
        /// Languages that it speaks, as two letters
        #[cfg_attr(feature = "validator", validate(length(min = 1, max = 20)))]
        pub languages: Vec<String>,
        /// Words that help to find it
        #[cfg_attr(feature = "validator", validate(length(max = 5)))]
        #[cfg_attr(feature = "serde", serde(default))]
        pub tags: Vec<String>,
    }

    /// What is missing before a bot can be in the public list
    pub struct BotListingStatus {
        /// Whether people can find it right now
        pub listed: bool,
        /// Whether it may be in the list
        pub qualifies: bool,
        /// Whether we removed it and it can't come back
        pub banned: bool,
        /// Whether anyone may invite it
        pub public: bool,
        pub has_avatar: bool,
        pub servers: u32,
        pub servers_needed: u32,
        /// Whether somebody on our team has checked it
        pub verified: bool,
        /// What waits for somebody to check it
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        pub request: Option<BotListing>,
        /// Why the last request was turned down
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        pub answer: Option<String>,
        /// How it appears, or appeared before it was taken out
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        pub listing: Option<BotListing>,
    }

    /// Bot in the public list
    pub struct ListedBot {
        #[cfg_attr(feature = "serde", serde(rename = "_id"))]
        pub id: String,
        pub name: String,
        pub avatar: File,
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        pub banner: Option<File>,
        pub description: String,
        pub category: BotCategory,
        pub languages: Vec<String>,
        pub tags: Vec<String>,
        /// How many servers use it
        pub servers: u32,
        pub online: bool,
        /// Whether it belongs to the Murphy team
        pub official: bool,
    }

    /// What to look for in the list of bots
    #[cfg_attr(feature = "rocket", derive(FromForm))]
    pub struct OptionsBotList {
        /// Words from the name, the description or the tags
        pub query: Option<String>,
        /// Only bots that do this, by the name of the category
        pub category: Option<String>,
        /// Only bots that speak this language, as two letters
        pub language: Option<String>,
        /// Newest first, instead of the most popular
        pub newest: Option<bool>,
        /// How many to skip
        pub skip: Option<usize>,
    }

    /// Part of the list of bots
    pub struct BotListResponse {
        pub bots: Vec<ListedBot>,
        /// How many there are in total
        pub total: u32,
    }

    /// Optional fields on bot object
    pub enum FieldsBot {
        Token,
        InteractionsURL,
    }

    /// Flags that may be attributed to a bot
    #[repr(u32)]
    pub enum BotFlags {
        Verified = 1,
        Official = 2,
    }

    /// Public Bot
    pub struct PublicBot {
        /// Bot Id
        #[cfg_attr(feature = "serde", serde(rename = "_id"))]
        pub id: String,

        /// Bot Username
        pub username: String,
        /// Profile Avatar
        #[cfg_attr(
            feature = "serde",
            serde(skip_serializing_if = "String::is_empty", default)
        )]
        pub avatar: String,
        /// Profile Description
        #[cfg_attr(
            feature = "serde",
            serde(skip_serializing_if = "String::is_empty", default)
        )]
        pub description: String,
        /// URL for privacy policy
        #[cfg_attr(
            feature = "serde",
            serde(skip_serializing_if = "String::is_empty", default)
        )]
        pub privacy_policy_url: String,
        /// URL for terms of service
        #[cfg_attr(
            feature = "serde",
            serde(skip_serializing_if = "String::is_empty", default)
        )]
        pub terms_of_service_url: String,
        /// Permissions the bot will ask for
        #[cfg_attr(
            feature = "serde",
            serde(skip_serializing_if = "Option::is_none", default)
        )]
        pub default_permissions: Option<i64>,
        /// Whether our team has checked it
        #[cfg_attr(feature = "serde", serde(default))]
        pub verified: bool,
    }

    /// Bot Response
    pub struct FetchBotResponse {
        /// Bot object
        pub bot: Bot,
        /// User object
        pub user: User,
    }

    /// Bot Details
    #[derive(Default)]
    #[cfg_attr(feature = "validator", derive(validator::Validate))]
    pub struct DataCreateBot {
        /// Bot username
        #[cfg_attr(
            feature = "validator",
            validate(length(min = 2, max = 32), regex = "super::RE_USERNAME")
        )]
        pub name: String,
    }

    /// New Bot Details
    #[derive(Default)]
    #[cfg_attr(feature = "validator", derive(validator::Validate))]
    pub struct DataEditBot {
        /// Bot username
        #[cfg_attr(
            feature = "validator",
            validate(length(min = 2, max = 32), regex = "super::RE_USERNAME")
        )]
        #[serde(skip_serializing_if = "Option::is_none")]
        pub name: Option<String>,
        /// Whether the bot can be added by anyone
        pub public: Option<bool>,
        /// The permissions the bot will ask to have upon being invited to a server,
        #[serde(skip_serializing_if = "Option::is_none")]
        pub default_permissions: Option<i64>,

        /// Whether analytics should be gathered for this bot
        ///
        /// Must be enabled in order to show up on the server list.
        pub analytics: Option<bool>,
        /// Interactions URL
        #[cfg_attr(feature = "validator", validate(length(min = 1, max = 2048)))]
        pub interactions_url: Option<String>,
        /// Fields to remove from bot object
        #[cfg_attr(feature = "serde", serde(default))]
        pub remove: Vec<FieldsBot>,
    }

    /// Where we are inviting a bot to
    #[serde(untagged)]
    pub enum InviteBotDestination {
        /// Invite to a server
        Server {
            /// Server Id
            server: String,
        },
        /// Invite to a group
        Group {
            /// Group Id
            group: String,
        },
    }

    /// Owned Bots Response
    ///
    /// Both lists are sorted by their IDs.
    ///
    /// TODO: user should be in bot object
    pub struct OwnedBotsResponse {
        /// Bot objects
        pub bots: Vec<Bot>,
        /// User objects
        pub users: Vec<User>,
    }

    /// Bot with user response
    pub struct BotWithUserResponse {
        #[serde(flatten)]
        pub bot: Bot,
        pub user: User,
    }
);
