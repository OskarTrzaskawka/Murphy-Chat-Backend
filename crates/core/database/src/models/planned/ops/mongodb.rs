use bson::{to_document, Document};
use murphy_result::Result;

use crate::{MongoDb, ScheduledMessage, ServerEvent};

use super::AbstractPlanned;

static EVENTS: &str = "server_events";
static MESSAGES: &str = "scheduled_messages";

#[async_trait]
impl AbstractPlanned for MongoDb {
    /// Insert an event, or replace it if it is there already
    async fn save_event(&self, event: &ServerEvent) -> Result<()> {
        let document =
            to_document(event).map_err(|_| create_database_error!("to_document", EVENTS))?;
        self.col::<Document>(EVENTS)
            .replace_one(doc! { "_id": &event.id }, document)
            .upsert(true)
            .await
            .map(|_| ())
            .map_err(|_| create_database_error!("replace_one", EVENTS))
    }

    /// Fetch an event by its id
    async fn fetch_event(&self, id: &str) -> Result<ServerEvent> {
        query!(self, find_one_by_id, EVENTS, id)?.ok_or_else(|| create_error!(NotFound))
    }

    /// Fetch all events of a server, the next one first
    async fn fetch_events(&self, server: &str) -> Result<Vec<ServerEvent>> {
        let events: Result<Vec<ServerEvent>> =
            query!(self, find, EVENTS, doc! { "server": server });
        let mut events = events?;
        events.sort_by_key(|event| event.starts_at);
        Ok(events)
    }

    /// Delete an event
    async fn delete_event(&self, id: &str) -> Result<()> {
        query!(self, delete_one_by_id, EVENTS, id).map(|_| ())
    }

    /// Add somebody to the people who want to come, or take them away
    async fn set_event_interest(&self, id: &str, user: &str, interested: bool) -> Result<()> {
        let change = if interested {
            doc! { "$addToSet": { "interested": user } }
        } else {
            doc! { "$pull": { "interested": user } }
        };
        self.col::<Document>(EVENTS)
            .update_one(doc! { "_id": id }, change)
            .await
            .map(|_| ())
            .map_err(|_| create_database_error!("update_one", EVENTS))
    }

    /// Find an event that starts before this time and mark it
    async fn claim_event(&self, before: i64, reminded: i32) -> Result<Option<ServerEvent>> {
        self.col::<ServerEvent>(EVENTS)
            .find_one_and_update(
                doc! {
                    "starts_at": { "$lte": before },
                    "reminded": { "$lt": reminded }
                },
                doc! { "$set": { "reminded": reminded } },
            )
            .await
            .map_err(|_| create_database_error!("find_one_and_update", EVENTS))
    }

    /// Fetch all events that started before this time
    async fn fetch_events_before(&self, before: i64) -> Result<Vec<ServerEvent>> {
        query!(self, find, EVENTS, doc! { "starts_at": { "$lte": before } })
    }

    /// Keep a message to send it later
    async fn insert_scheduled(&self, message: &ScheduledMessage) -> Result<()> {
        query!(self, insert_one, MESSAGES, message).map(|_| ())
    }

    /// Fetch everything somebody wants to send later, the next one first
    async fn fetch_scheduled(&self, user: &str) -> Result<Vec<ScheduledMessage>> {
        let messages: Result<Vec<ScheduledMessage>> =
            query!(self, find, MESSAGES, doc! { "user": user });
        let mut messages = messages?;
        messages.sort_by_key(|message| message.at);
        Ok(messages)
    }

    /// Delete a message that would be sent later
    async fn delete_scheduled(&self, user: &str, id: &str) -> Result<()> {
        query!(
            self,
            delete_one,
            MESSAGES,
            doc! { "_id": id, "user": user }
        )
        .map(|_| ())
    }

    /// Take a message that has to be sent by now
    async fn take_scheduled(&self, now: i64) -> Result<Option<ScheduledMessage>> {
        self.col::<ScheduledMessage>(MESSAGES)
            .find_one_and_delete(doc! {
                "at": { "$lte": now },
                "error": { "$exists": false }
            })
            .await
            .map_err(|_| create_database_error!("find_one_and_delete", MESSAGES))
    }
}
