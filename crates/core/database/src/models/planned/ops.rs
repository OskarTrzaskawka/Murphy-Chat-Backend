use murphy_result::Result;

use crate::{ScheduledMessage, ServerEvent};

#[cfg(feature = "mongodb")]
mod mongodb;
mod reference;

#[async_trait]
pub trait AbstractPlanned: Sync + Send {
    /// Insert an event, or replace it if it is there already
    async fn save_event(&self, event: &ServerEvent) -> Result<()>;

    /// Fetch an event by its id
    async fn fetch_event(&self, id: &str) -> Result<ServerEvent>;

    /// Fetch all events of a server, the next one first
    async fn fetch_events(&self, server: &str) -> Result<Vec<ServerEvent>>;

    /// Delete an event
    async fn delete_event(&self, id: &str) -> Result<()>;

    /// Add somebody to the people who want to come, or take them away
    async fn set_event_interest(&self, id: &str, user: &str, interested: bool) -> Result<()>;

    /// Find an event that starts before this time and mark it, so that
    /// people are only reminded once
    async fn claim_event(&self, before: i64, reminded: i32) -> Result<Option<ServerEvent>>;

    /// Fetch all events that started before this time
    async fn fetch_events_before(&self, before: i64) -> Result<Vec<ServerEvent>>;

    /// Keep a message to send it later
    async fn insert_scheduled(&self, message: &ScheduledMessage) -> Result<()>;

    /// Fetch everything somebody wants to send later, the next one first
    async fn fetch_scheduled(&self, user: &str) -> Result<Vec<ScheduledMessage>>;

    /// Delete a message that would be sent later
    async fn delete_scheduled(&self, user: &str, id: &str) -> Result<()>;

    /// Take a message that has to be sent by now
    async fn take_scheduled(&self, now: i64) -> Result<Option<ScheduledMessage>>;
}
