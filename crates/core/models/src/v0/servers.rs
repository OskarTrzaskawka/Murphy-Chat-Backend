use super::{Channel, File, RE_COLOUR, ServerSound};

use iso8601_timestamp::Timestamp;
use murphy_permissions::{Override, OverrideField};
use std::collections::HashMap;

#[cfg(feature = "validator")]
use validator::Validate;

#[cfg(feature = "rocket")]
use rocket::FromForm;

auto_derived_partial!(
    /// Server
    pub struct Server {
        /// Unique Id
        #[cfg_attr(feature = "serde", serde(rename = "_id"))]
        pub id: String,
        /// User id of the owner
        pub owner: String,

        /// Name of the server
        pub name: String,
        /// Description for the server
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        pub description: Option<String>,

        /// Channels within this server
        // TODO: investigate if this is redundant and can be removed
        pub channels: Vec<String>,
        /// Categories for this server
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        pub categories: Option<Vec<Category>>,
        /// Configuration for sending system event messages
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        pub system_messages: Option<SystemMessageChannels>,

        /// Roles for this server
        #[cfg_attr(
            feature = "serde",
            serde(
                default = "HashMap::<String, Role>::new",
                skip_serializing_if = "HashMap::<String, Role>::is_empty"
            )
        )]
        pub roles: HashMap<String, Role>,
        /// Default set of server and channel permissions
        pub default_permissions: i64,

        /// Icon attachment
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        pub icon: Option<File>,
        /// Banner attachment
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        pub banner: Option<File>,

        /// Bitfield of server flags
        #[cfg_attr(
            feature = "serde",
            serde(skip_serializing_if = "crate::if_zero_u32", default)
        )]
        pub flags: u32,

        /// Whether this server is flagged as not safe for work
        #[cfg_attr(
            feature = "serde",
            serde(skip_serializing_if = "crate::if_false", default)
        )]
        pub nsfw: bool,
        /// Whether to enable analytics
        #[cfg_attr(
            feature = "serde",
            serde(skip_serializing_if = "crate::if_false", default)
        )]
        pub analytics: bool,
        /// Whether this server should be publicly discoverable
        #[cfg_attr(
            feature = "serde",
            serde(skip_serializing_if = "crate::if_false", default)
        )]
        pub discoverable: bool,

        /// Until when the owner shares their Murphy Premium with this server
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        pub premium_until: Option<Timestamp>,

        /// Custom address of the server, it works as an invite that never expires
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        pub address: Option<String>,

        /// How the server appears in the public list
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        pub listing: Option<ServerListing>,

        /// Short tag that members can wear next to their name, shown with Murphy Premium
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        pub tag: Option<ServerTag>,

        /// What new members see first, and roles that they can choose
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        pub welcome: Option<ServerWelcome>,

        /// Short sounds that members can play in calls
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Vec::is_empty", default))]
        pub sounds: Vec<ServerSound>,

        /// Approximate amount of members in the server
        pub approximate_member_count: usize,
    },
    "PartialServer"
);

auto_derived_partial!(
    /// Role
    pub struct Role {
        /// Unique Id
        #[cfg_attr(feature = "serde", serde(rename = "_id"))]
        pub id: String,
        /// Role name
        pub name: String,
        /// Permissions available to this role
        pub permissions: OverrideField,
        /// Colour used for this role
        ///
        /// This can be any valid CSS colour
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        pub colour: Option<String>,
        /// Whether this role should be shown separately on the member sidebar
        #[cfg_attr(
            feature = "serde",
            serde(skip_serializing_if = "crate::if_false", default)
        )]
        pub hoist: bool,
        /// Ranking of this role
        #[cfg_attr(feature = "serde", serde(default))]
        pub rank: i64,
        /// Role icon
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        pub icon: Option<File>,
        /// Id of the bot that owns this role, if it is a managed role
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        pub owner: Option<String>
    },
    "PartialRole"
);

auto_derived!(
    /// Optional fields on server object
    pub enum FieldsServer {
        Description,
        Categories,
        SystemMessages,
        Icon,
        Banner,
        Address,
        Listing,
        Tag,
        Welcome,
    }

    /// What new members see first
    #[derive(Default)]
    #[cfg_attr(feature = "validator", derive(Validate))]
    pub struct ServerWelcome {
        /// Greeting
        #[cfg_attr(feature = "validator", validate(length(max = 500)))]
        #[cfg_attr(feature = "serde", serde(default))]
        pub text: String,
        /// Channels that are worth a look
        #[cfg_attr(feature = "validator", validate(length(max = 8)))]
        #[cfg_attr(feature = "validator", validate)]
        #[cfg_attr(feature = "serde", serde(default))]
        pub channels: Vec<WelcomeItem>,
        /// Roles that members give themselves
        #[cfg_attr(feature = "validator", validate(length(max = 50)))]
        #[cfg_attr(feature = "validator", validate)]
        #[cfg_attr(feature = "serde", serde(default))]
        pub roles: Vec<WelcomeItem>,
    }

    /// Channel or role on the welcome screen
    #[cfg_attr(feature = "validator", derive(Validate))]
    pub struct WelcomeItem {
        /// Id of the channel or role
        pub id: String,
        /// Emoji next to it, the character or the id of a custom one
        #[cfg_attr(feature = "validator", validate(length(max = 64)))]
        #[cfg_attr(feature = "serde", serde(default))]
        pub emoji: String,
        /// What it is for
        #[cfg_attr(feature = "validator", validate(length(max = 100)))]
        #[cfg_attr(feature = "serde", serde(default))]
        pub text: String,
    }

    /// What is kept out of a server automatically
    ///
    /// Only people who manage the server can see it, or others would know how
    /// to get around it.
    #[derive(Default)]
    #[cfg_attr(feature = "validator", derive(Validate))]
    #[cfg_attr(feature = "serde", serde(default))]
    pub struct ServerAutomod {
        /// Many messages within seconds, or the same one again and again
        pub spam: bool,
        /// Links to other servers, here and on Discord
        pub invites: bool,
        /// All links apart from `allowed_links`
        pub links: bool,
        /// Websites that may be linked to, such as `youtube.com`
        #[cfg_attr(feature = "validator", validate(length(max = 100)))]
        pub allowed_links: Vec<String>,
        /// Words that nobody may write, `*` at an end stands for anything
        #[cfg_attr(feature = "validator", validate(length(max = 500)))]
        pub words: Vec<String>,
        /// How many people and roles one message may mention, 0 for any number
        pub mentions: u32,
        /// Nobody can join for a while after many people joined at once
        pub raid: bool,
        /// For how many minutes to time somebody out, 0 to only refuse the message
        #[cfg_attr(feature = "validator", validate(range(max = 40320)))]
        pub timeout: u32,
        /// Roles that all of this doesn't apply to
        #[cfg_attr(feature = "validator", validate(length(max = 50)))]
        pub exempt_roles: Vec<String>,
        /// Channels where all of this doesn't apply
        #[cfg_attr(feature = "validator", validate(length(max = 100)))]
        pub exempt_channels: Vec<String>,
    }

    /// Why something was kept out of a server
    #[derive(Copy)]
    pub enum AutomodRule {
        Spam,
        Invites,
        Links,
        Words,
        Mentions,
        Raid,
    }

    /// Short tag of a server
    pub struct ServerTag {
        /// Two to four letters or digits
        pub text: String,
        /// Name of the picture
        pub icon: String,
        /// Colour of the picture, as `#rrggbb`
        pub colour: String,
        /// Whether people who see the tag can join the server with it
        #[cfg_attr(feature = "serde", serde(default))]
        pub open: bool,
    }

    /// Whether a tag can be used
    pub struct TagAvailability {
        /// Two to four letters or digits that are allowed
        pub valid: bool,
        /// No other server has it
        pub available: bool,
    }

    /// What a server in the public list is about
    #[derive(Copy, Hash)]
    pub enum ServerCategory {
        Community,
        Gaming,
        Music,
        Entertainment,
        Art,
        Technology,
        Education,
        Support,
        Other,
    }

    /// How a server appears in the public list
    #[cfg_attr(feature = "validator", derive(Validate))]
    pub struct ServerListing {
        /// What it is about
        pub category: ServerCategory,
        /// Language that people write in, as two letters
        #[cfg_attr(feature = "validator", validate(length(min = 2, max = 2)))]
        pub language: String,
        /// Words that help to find it
        #[cfg_attr(feature = "validator", validate(length(max = 5)))]
        #[cfg_attr(feature = "serde", serde(default))]
        pub tags: Vec<String>,
    }

    /// What is missing before a server can be in the public list
    pub struct ServerListingStatus {
        /// Whether people can find it right now
        pub listed: bool,
        /// Whether it may be in the list
        pub qualifies: bool,
        /// Whether we removed it and it can't come back
        pub banned: bool,
        pub has_icon: bool,
        pub has_description: bool,
        pub members: u32,
        pub members_needed: u32,
        pub days: u32,
        pub days_needed: u32,
    }

    /// Server in the public list
    pub struct ListedServer {
        #[cfg_attr(feature = "serde", serde(rename = "_id"))]
        pub id: String,
        pub name: String,
        pub description: String,
        pub icon: File,
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        pub banner: Option<File>,
        pub category: ServerCategory,
        pub language: String,
        pub tags: Vec<String>,
        pub members: u32,
        pub online: u32,
        /// Whether its owner has Murphy Premium
        pub premium: bool,
        /// Whether it belongs to the Murphy team
        pub official: bool,
        /// Tag that its members can wear
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        pub tag: Option<ServerTag>,
    }

    /// Order of the public list
    #[derive(Copy)]
    #[cfg_attr(feature = "rocket", derive(rocket::FromFormField))]
    pub enum ServerListOrder {
        Popular,
        Active,
        New,
    }

    /// What to look for in the public list
    #[cfg_attr(feature = "rocket", derive(FromForm))]
    pub struct OptionsServerList {
        /// Words from the name, the description or the tags
        pub query: Option<String>,
        /// Only servers about this, by the name of the category
        pub category: Option<String>,
        /// Only servers in this language, as two letters
        pub language: Option<String>,
        /// What comes first
        pub order: Option<ServerListOrder>,
        /// How many to skip
        pub skip: Option<usize>,
    }

    /// Part of the public list
    pub struct ServerListResponse {
        pub servers: Vec<ListedServer>,
        /// How many there are in total
        pub total: u32,
    }

    /// Custom address of a server
    pub struct DataSetServerAddress {
        /// Small letters, digits and hyphens
        pub address: String,
    }

    /// Optional fields on server object
    pub enum FieldsRole {
        Colour,
        Icon,
    }

    /// Channel category
    #[cfg_attr(feature = "validator", derive(Validate))]
    pub struct Category {
        /// Unique ID for this category
        #[cfg_attr(feature = "validator", validate(length(min = 1, max = 32)))]
        pub id: String,
        /// Title for this category
        #[cfg_attr(feature = "validator", validate(length(min = 1, max = 32)))]
        pub title: String,
        /// Channels in this category
        pub channels: Vec<String>,
    }

    /// System message channel assignments
    pub struct SystemMessageChannels {
        /// ID of channel to send user join messages in
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        pub user_joined: Option<String>,
        /// ID of channel to send user left messages in
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        pub user_left: Option<String>,
        /// ID of channel to send user kicked messages in
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        pub user_kicked: Option<String>,
        /// ID of channel to send user banned messages in
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        pub user_banned: Option<String>,
    }

    /// Information about new server to create
    #[derive(Default)]
    #[cfg_attr(feature = "validator", derive(Validate))]
    pub struct DataCreateServer {
        /// Server name
        #[cfg_attr(feature = "validator", validate(length(min = 1, max = 32)))]
        pub name: String,
        /// Server description
        #[cfg_attr(feature = "validator", validate(length(min = 0, max = 1024)))]
        pub description: Option<String>,
        /// Whether this server is age-restricted
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        pub nsfw: Option<bool>,
    }

    /// Information about new role to create
    #[cfg_attr(feature = "validator", derive(Validate))]
    pub struct DataCreateRole {
        /// Role name
        #[cfg_attr(feature = "validator", validate(length(min = 1, max = 32)))]
        pub name: String,
        /// Ranking position
        ///
        /// Smaller values take priority.
        ///
        /// **Removed** - no effect, use the edit server role positions route
        pub rank: Option<i64>,
    }

    /// Response after creating new role
    // TODO: remove this in favor of just Role
    pub struct NewRoleResponse {
        /// Id of the role
        pub id: String,
        /// New role
        pub role: Role,
    }

    /// Information returned when creating server
    pub struct CreateServerLegacyResponse {
        /// Server object
        pub server: Server,
        /// Default channels
        pub channels: Vec<Channel>,
    }

    /// Options when fetching server
    #[cfg_attr(feature = "rocket", derive(FromForm))]
    pub struct OptionsFetchServer {
        /// Whether to include channels
        pub include_channels: Option<bool>,
    }

    /// Fetch server information
    #[serde(untagged)]
    pub enum FetchServerResponse {
        JustServer(Server),
        ServerWithChannels {
            #[serde(flatten)]
            server: Server,
            channels: Vec<Channel>,
        },
    }

    /// New server information
    #[cfg_attr(feature = "validator", derive(Validate))]
    pub struct DataEditServer {
        /// Server name
        #[cfg_attr(feature = "validator", validate(length(min = 1, max = 32)))]
        pub name: Option<String>,
        /// Server description
        #[cfg_attr(feature = "validator", validate(length(min = 0, max = 1024)))]
        pub description: Option<String>,

        /// Attachment Id for icon
        pub icon: Option<String>,
        /// Attachment Id for banner
        pub banner: Option<String>,

        /// Category structure for server
        #[cfg_attr(feature = "validator", validate)]
        pub categories: Option<Vec<Category>>,
        /// System message configuration
        pub system_messages: Option<SystemMessageChannels>,

        /// Bitfield of server flags
        #[cfg_attr(feature = "validator", serde(skip_serializing_if = "Option::is_none"))]
        pub flags: Option<i32>,

        // Whether this server is age-restricted
        // nsfw: Option<bool>,
        /// Whether this server is public and should show up on the server list
        pub discoverable: Option<bool>,
        /// Whether analytics should be collected for this server
        ///
        /// Must be enabled in order to show up on the server list.
        pub analytics: Option<bool>,

        /// User id of the new owner
        pub owner: Option<String>,

        /// Fields to remove from server object
        #[cfg_attr(feature = "serde", serde(default))]
        pub remove: Vec<FieldsServer>,
    }

    /// New role information
    #[cfg_attr(feature = "validator", derive(Validate))]
    pub struct DataEditRole {
        /// Role name
        #[cfg_attr(feature = "validator", validate(length(min = 1, max = 32)))]
        pub name: Option<String>,
        /// Role colour
        #[cfg_attr(
            feature = "validator",
            validate(length(min = 1, max = 128), regex = "RE_COLOUR")
        )]
        pub colour: Option<String>,
        /// Whether this role should be displayed separately
        pub hoist: Option<bool>,
        /// Ranking position
        ///
        /// **Removed** - no effect, use the edit server role positions route
        pub rank: Option<i64>,
        /// Role icon
        ///
        /// Provide an Autumn attachment Id.
        #[cfg_attr(feature = "validator", validate(length(min = 1, max = 128)))]
        pub icon: Option<String>,
        /// Fields to remove from role object
        #[cfg_attr(feature = "serde", serde(default))]
        pub remove: Vec<FieldsRole>,
    }

    /// New role permissions
    pub struct DataSetServerRolePermission {
        /// Allow / deny values for the role in this server.
        pub permissions: Override,
    }

    /// Options when leaving a server
    #[cfg_attr(feature = "rocket", derive(FromForm))]
    pub struct OptionsServerDelete {
        /// Whether to not send a leave message
        pub leave_silently: Option<bool>,
    }

    /// New role positions
    pub struct DataEditRoleRanks {
        pub ranks: Vec<String>,
    }
);
