use murphy_models::v0::{self, ReplyIntent};
use murphy_result::Result;

use crate::util::encryption::data_key;

/// How long before an event people are reminded of it, in milliseconds
pub const REMINDER_BEFORE: i64 = 15 * 60 * 1000;

const HOUR: i64 = 60 * 60 * 1000;
const WEEK: i64 = 7 * 24 * HOUR;

auto_derived!(
    /// Something that happens in a server at some point
    pub struct ServerEvent {
        /// Unique Id
        #[serde(rename = "_id")]
        pub id: String,
        /// Server that it is in
        pub server: String,
        /// Who made it
        pub creator: String,
        pub name: String,
        pub description: String,
        /// When it starts, in milliseconds since 1970
        pub starts_at: i64,
        #[serde(skip_serializing_if = "Option::is_none", default)]
        pub ends_at: Option<i64>,
        #[serde(skip_serializing_if = "Option::is_none", default)]
        pub channel: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none", default)]
        pub place: Option<String>,
        /// Whether it happens again a week later
        pub weekly: bool,
        /// People who want to come
        pub interested: Vec<String>,
        /// 0 for nobody was reminded, 1 for before it starts, 2 for when it started
        pub reminded: i32,
    }

    /// Message that is sent later
    pub struct ScheduledMessage {
        /// Unique Id
        #[serde(rename = "_id")]
        pub id: String,
        /// Who sends it
        pub user: String,
        pub channel: String,
        /// Encrypted like every other message
        pub content: String,
        pub replies: Vec<ReplyIntent>,
        /// When to send it, in milliseconds since 1970
        pub at: i64,
        /// Why it could not be sent
        #[serde(skip_serializing_if = "Option::is_none", default)]
        pub error: Option<String>,
    }
);

impl ServerEvent {
    /// When it is over, events without an end last for three hours
    pub fn over_at(&self) -> i64 {
        self.ends_at.unwrap_or(self.starts_at + 3 * HOUR)
    }

    /// The same event a week after it was the last time
    pub fn next_week(mut self, now: i64) -> ServerEvent {
        let weeks = (now - self.over_at()).max(0) / WEEK + 1;
        self.starts_at += weeks * WEEK;
        self.ends_at = self.ends_at.map(|end| end + weeks * WEEK);
        self.reminded = 0;
        self
    }

    /// What somebody gets to see
    pub fn into_model(self, perspective: &str) -> v0::ServerEvent {
        v0::ServerEvent {
            going: self.interested.iter().any(|id| id == perspective),
            interested: self.interested.len(),
            id: self.id,
            server: self.server,
            creator: self.creator,
            name: self.name,
            description: self.description,
            starts_at: self.starts_at,
            ends_at: self.ends_at,
            channel: self.channel,
            place: self.place,
            weekly: self.weekly,
        }
    }
}

impl ScheduledMessage {
    /// Encrypt the text before it is stored
    pub async fn seal(mut self) -> Result<ScheduledMessage> {
        self.content = data_key().await.encrypt(&self.content, &self.id)?;
        Ok(self)
    }

    /// Text that can be read
    pub async fn text(&self) -> String {
        data_key().await.decrypt(&self.content, &self.id)
    }

    /// What its author gets to see
    pub async fn into_model(self) -> v0::ScheduledMessage {
        v0::ScheduledMessage {
            content: self.text().await,
            id: self.id,
            channel: self.channel,
            replies: self.replies,
            at: self.at,
            error: self.error,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weekly_events_move_on() {
        let event = ServerEvent {
            id: "event".to_string(),
            server: "server".to_string(),
            creator: "user".to_string(),
            name: "Game night".to_string(),
            description: String::new(),
            starts_at: 0,
            ends_at: Some(HOUR),
            channel: None,
            place: None,
            weekly: true,
            interested: vec!["user".to_string()],
            reminded: 2,
        };

        let next = event.clone().next_week(2 * HOUR);
        assert_eq!(next.starts_at, WEEK);
        assert_eq!(next.ends_at, Some(WEEK + HOUR));
        assert_eq!(next.reminded, 0);

        // the server was off for more than two weeks
        let next = event.next_week(2 * WEEK + 2 * HOUR);
        assert_eq!(next.starts_at, 3 * WEEK);
        assert!(next.clone().into_model("user").going);
        assert!(!next.into_model("other").going);
    }
}
