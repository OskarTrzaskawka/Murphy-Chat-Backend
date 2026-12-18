use murphy_result::Result;

use crate::{ReferenceDb, ScheduledMessage, ServerEvent};

use super::AbstractPlanned;

#[async_trait]
impl AbstractPlanned for ReferenceDb {
    /// Insert an event, or replace it if it is there already
    async fn save_event(&self, event: &ServerEvent) -> Result<()> {
        let mut events = self.server_events.lock().await;
        events.insert(event.id.clone(), event.clone());
        Ok(())
    }

    /// Fetch an event by its id
    async fn fetch_event(&self, id: &str) -> Result<ServerEvent> {
        let events = self.server_events.lock().await;
        events
            .get(id)
            .cloned()
            .ok_or_else(|| create_error!(NotFound))
    }

    /// Fetch all events of a server, the next one first
    async fn fetch_events(&self, server: &str) -> Result<Vec<ServerEvent>> {
        let events = self.server_events.lock().await;
        let mut events: Vec<ServerEvent> = events
            .values()
            .filter(|event| event.server == server)
            .cloned()
            .collect();
        events.sort_by_key(|event| event.starts_at);
        Ok(events)
    }

    /// Delete an event
    async fn delete_event(&self, id: &str) -> Result<()> {
        self.server_events.lock().await.remove(id);
        Ok(())
    }

    /// Add somebody to the people who want to come, or take them away
    async fn set_event_interest(&self, id: &str, user: &str, interested: bool) -> Result<()> {
        let mut events = self.server_events.lock().await;
        let event = events.get_mut(id).ok_or_else(|| create_error!(NotFound))?;
        event.interested.retain(|id| id != user);
        if interested {
            event.interested.push(user.to_string());
        }
        Ok(())
    }

    /// Find an event that starts before this time and mark it
    async fn claim_event(&self, before: i64, reminded: i32) -> Result<Option<ServerEvent>> {
        let mut events = self.server_events.lock().await;
        Ok(events
            .values_mut()
            .find(|event| event.starts_at <= before && event.reminded < reminded)
            .map(|event| {
                let found = event.clone();
                event.reminded = reminded;
                found
            }))
    }

    /// Fetch all events that started before this time
    async fn fetch_events_before(&self, before: i64) -> Result<Vec<ServerEvent>> {
        let events = self.server_events.lock().await;
        Ok(events
            .values()
            .filter(|event| event.starts_at <= before)
            .cloned()
            .collect())
    }

    /// Keep a message to send it later
    async fn insert_scheduled(&self, message: &ScheduledMessage) -> Result<()> {
        let mut messages = self.scheduled_messages.lock().await;
        messages.insert(message.id.clone(), message.clone());
        Ok(())
    }

    /// Fetch everything somebody wants to send later, the next one first
    async fn fetch_scheduled(&self, user: &str) -> Result<Vec<ScheduledMessage>> {
        let messages = self.scheduled_messages.lock().await;
        let mut messages: Vec<ScheduledMessage> = messages
            .values()
            .filter(|message| message.user == user)
            .cloned()
            .collect();
        messages.sort_by_key(|message| message.at);
        Ok(messages)
    }

    /// Delete a message that would be sent later
    async fn delete_scheduled(&self, user: &str, id: &str) -> Result<()> {
        let mut messages = self.scheduled_messages.lock().await;
        if messages.get(id).is_some_and(|message| message.user == user) {
            messages.remove(id);
        }
        Ok(())
    }

    /// Take a message that has to be sent by now
    async fn take_scheduled(&self, now: i64) -> Result<Option<ScheduledMessage>> {
        let mut messages = self.scheduled_messages.lock().await;
        let id = messages
            .values()
            .find(|message| message.at <= now && message.error.is_none())
            .map(|message| message.id.clone());
        Ok(id.and_then(|id| messages.remove(&id)))
    }
}
