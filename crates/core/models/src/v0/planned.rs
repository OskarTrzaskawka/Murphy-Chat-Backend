use super::ReplyIntent;

#[cfg(feature = "validator")]
use validator::Validate;

auto_derived!(
    /// Something that happens in a server at some point
    pub struct ServerEvent {
        /// Unique Id
        #[cfg_attr(feature = "serde", serde(rename = "_id"))]
        pub id: String,
        /// Server that it is in
        pub server: String,
        /// Who made it
        pub creator: String,
        pub name: String,
        pub description: String,
        /// When it starts, in milliseconds since 1970
        pub starts_at: i64,
        /// When it ends, in milliseconds since 1970
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        pub ends_at: Option<i64>,
        /// Channel that it happens in
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        pub channel: Option<String>,
        /// Somewhere else that it happens
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        pub place: Option<String>,
        /// Whether it happens again a week later
        pub weekly: bool,
        /// How many people want to come
        pub interested: usize,
        /// Whether you are one of them, you get a reminder then
        pub going: bool,
    }

    /// Plan an event
    #[cfg_attr(feature = "validator", derive(Validate))]
    pub struct DataServerEvent {
        #[cfg_attr(feature = "validator", validate(length(min = 1, max = 100)))]
        pub name: String,
        #[cfg_attr(feature = "validator", validate(length(max = 1000)))]
        #[cfg_attr(feature = "serde", serde(default))]
        pub description: String,
        /// When it starts, in milliseconds since 1970
        pub starts_at: i64,
        /// When it ends, in milliseconds since 1970
        pub ends_at: Option<i64>,
        /// Channel that it happens in
        pub channel: Option<String>,
        /// Somewhere else that it happens
        #[cfg_attr(feature = "validator", validate(length(max = 100)))]
        pub place: Option<String>,
        /// Whether it happens again a week later
        #[cfg_attr(feature = "serde", serde(default))]
        pub weekly: bool,
    }

    /// Message that is sent later
    pub struct ScheduledMessage {
        /// Unique Id
        #[cfg_attr(feature = "serde", serde(rename = "_id"))]
        pub id: String,
        pub channel: String,
        pub content: String,
        pub replies: Vec<ReplyIntent>,
        /// When to send it, in milliseconds since 1970
        pub at: i64,
        /// Why it could not be sent
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        pub error: Option<String>,
    }

    /// Send a message later
    #[cfg_attr(feature = "validator", derive(Validate))]
    pub struct DataScheduleMessage {
        #[cfg_attr(feature = "validator", validate(length(min = 1)))]
        pub content: String,
        #[cfg_attr(feature = "serde", serde(default))]
        pub replies: Vec<ReplyIntent>,
        /// When to send it, in milliseconds since 1970
        pub at: i64,
    }

    /// Language to translate to
    pub struct DataTranslate {
        /// Such as `en` or `pl`
        pub to: String,
    }

    /// Text of a message in another language
    pub struct TranslatedMessage {
        pub text: String,
        /// Language that it was written in
        pub from: String,
    }

    /// Short sound that can be played in calls
    pub struct ServerSound {
        /// Unique Id
        pub id: String,
        pub name: String,
        /// Emoji on its button, the character or the id of a custom one
        #[cfg_attr(feature = "serde", serde(default))]
        pub emoji: String,
        /// Id of the attachment with the sound
        pub file: String,
    }

    /// Add a sound to a server
    #[cfg_attr(feature = "validator", derive(Validate))]
    pub struct DataCreateSound {
        #[cfg_attr(feature = "validator", validate(length(min = 1, max = 32)))]
        pub name: String,
        #[cfg_attr(feature = "validator", validate(length(max = 64)))]
        #[cfg_attr(feature = "serde", serde(default))]
        pub emoji: String,
        /// Id of an uploaded attachment
        pub file: String,
    }
);
