use bson::{to_bson, Document};
use futures::try_join;
use futures::StreamExt;
use mongodb::options::FindOptions;
use murphy_models::v0::{Embed, MessageContains, MessageSort};
use murphy_result::Result;
use std::collections::{HashMap, HashSet};
use std::time::SystemTime;
use ulid::Ulid;

use crate::util::encryption::{data_key, DataKey};
use crate::{
    AppendMessage, DocumentId, FieldsMessage, IntoDocumentPath, Message, MessageQuery,
    MessageTimePeriod, MongoDb, PartialMessage,
};

use super::AbstractMessages;

static COL: &str = "messages";

/// Most messages a search looks through, starting with the newest or oldest
const MAX_SEARCHED: usize = 50_000;

/// Make the text of a message readable again
fn open(key: &DataKey, mut message: Message) -> Message {
    if let Some(content) = &message.content {
        message.content = Some(key.decrypt(content, &message.id));
    }
    for text in written(&mut message.embeds) {
        *text = key.decrypt(text, &message.id);
    }
    message
}

/// Make the text of embeds unreadable for the database
fn seal(key: &DataKey, embeds: &mut Option<Vec<Embed>>, id: &str) -> Result<()> {
    for text in written(embeds) {
        *text = key.encrypt(text, id)?;
    }
    Ok(())
}

/// What somebody wrote into embeds, as opposed to what comes from websites
fn written(embeds: &mut Option<Vec<Embed>>) -> impl Iterator<Item = &mut String> {
    embeds
        .iter_mut()
        .flatten()
        .filter_map(|embed| match embed {
            Embed::Text(text) => Some([
                text.title.as_mut(),
                text.description.as_mut(),
                text.footer.as_mut(),
            ]),
            _ => None,
        })
        .flatten()
        .flatten()
}

/// Whether there is a link in some text
fn has_link(text: &str) -> bool {
    text.contains("https://") || text.contains("http://")
}

/// Words and "exact phrases" somebody searches for
fn search_terms(query: &str) -> Vec<String> {
    query
        .to_lowercase()
        .split('"')
        .enumerate()
        .flat_map(|(index, part)| {
            if index % 2 == 1 {
                vec![part.trim().to_string()]
            } else {
                part.split_whitespace().map(str::to_string).collect()
            }
        })
        .filter(|term| !term.is_empty())
        .collect()
}

#[async_trait]
impl AbstractMessages for MongoDb {
    /// Insert a new message into the database
    async fn insert_message(&self, message: &Message) -> Result<()> {
        let mut message = message.clone();
        if let Some(content) = &message.content {
            message.content = Some(data_key().await.encrypt(content, &message.id)?);
        }
        seal(data_key().await, &mut message.embeds, &message.id)?;

        query!(self, insert_one, COL, &message).map(|_| ())
    }

    /// Fetch a message by its id
    async fn fetch_message(&self, id: &str) -> Result<Message> {
        let message: Option<Message> = query!(self, find_one_by_id, COL, id)?;
        let key = data_key().await;
        message
            .map(|message| open(key, message))
            .ok_or_else(|| create_error!(NotFound))
    }

    /// Fetch multiple messages by given query
    async fn fetch_messages(&self, query: MessageQuery) -> Result<Vec<Message>> {
        let mut filter = doc! {};

        // 1. Apply message filters
        if let Some(channel) = query.filter.channel {
            filter.insert("channel", channel);
        }

        if let Some(channels) = query.filter.channels {
            filter.insert("channel", doc! { "$in": channels });
        }

        match query.filter.has {
            Some(MessageContains::File) => {
                filter.insert("attachments.0", doc! { "$exists": true });
            }
            Some(MessageContains::Image) => {
                filter.insert("attachments.metadata.type", "Image");
            }
            Some(MessageContains::Video) => {
                filter.insert("attachments.metadata.type", "Video");
            }
            Some(MessageContains::Sound) => {
                filter.insert("attachments.metadata.type", "Audio");
            }
            Some(MessageContains::Link) | None => {}
        }
        // what is in the text only shows once it was decrypted
        let only_links = query.filter.has == Some(MessageContains::Link);

        if let Some(author) = query.filter.author {
            filter.insert("author", author);
        }

        let key = data_key().await;
        let terms = query
            .filter
            .query
            .as_deref()
            .map(search_terms)
            .unwrap_or_default();

        if let Some(pinned) = query.filter.pinned {
            filter.insert("pinned", pinned);
        };

        // 2. Find query limit
        let limit = query.limit.unwrap_or(50);

        // 3. Apply message time period
        match query.time_period {
            MessageTimePeriod::Relative { nearby } => {
                // 3.1. Prepare filters
                let mut older_message_filter = filter.clone();
                let mut newer_message_filter = filter;

                older_message_filter.insert(
                    "_id",
                    doc! {
                        "$lt": &nearby
                    },
                );

                newer_message_filter.insert(
                    "_id",
                    doc! {
                        "$gte": &nearby
                    },
                );

                // 3.2. Execute in both directions
                let (a, b) = try_join!(
                    self.find_with_options::<_, Message>(
                        COL,
                        newer_message_filter,
                        FindOptions::builder()
                            .limit(limit / 2 + 1)
                            .sort(doc! {
                                "_id": 1_i32
                            })
                            .build(),
                    ),
                    self.find_with_options::<_, Message>(
                        COL,
                        older_message_filter,
                        FindOptions::builder()
                            .limit(limit / 2 + 1)
                            .sort(doc! {
                                "_id": -1_i32
                            })
                            .build(),
                    )
                )
                .map_err(|_| create_database_error!("find", COL))?;

                Ok([a, b]
                    .concat()
                    .into_iter()
                    .map(|message| open(key, message))
                    .collect())
            }
            MessageTimePeriod::Absolute {
                before,
                after,
                sort,
            } => {
                // 3.1. Apply message ID filter
                if let Some(doc) = match (before, after) {
                    (Some(before), Some(after)) => Some(doc! {
                        "$lt": before,
                        "$gt": after
                    }),
                    (Some(before), _) => Some(doc! {
                        "$lt": before
                    }),
                    (_, Some(after)) => Some(doc! {
                        "$gt": after
                    }),
                    _ => None,
                } {
                    filter.insert("_id", doc);
                }

                // 3.2. Execute with given message sort
                let sort = match sort.unwrap_or(MessageSort::Latest) {
                    // Sort by oldest first
                    MessageSort::Oldest => doc! { "_id": 1_i32 },
                    // Sort by latest first. Text is encrypted, so the database
                    // can't tell how relevant it is
                    MessageSort::Latest | MessageSort::Relevance => doc! { "_id": -1_i32 },
                };

                if terms.is_empty() && !only_links {
                    return self
                        .find_with_options::<_, Message>(
                            COL,
                            filter,
                            FindOptions::builder().limit(limit).sort(sort).build(),
                        )
                        .await
                        .map(|messages| {
                            messages
                                .into_iter()
                                .map(|message| open(key, message))
                                .collect()
                        })
                        .map_err(|_| create_database_error!("find", COL));
                }

                // 3.3. Look for the words ourselves, only we can read the text
                let mut cursor = self
                    .col::<Message>(COL)
                    .find(filter)
                    .sort(sort)
                    .limit(MAX_SEARCHED as i64)
                    .await
                    .map_err(|_| create_database_error!("find", COL))?;

                let mut found = vec![];
                while let Some(message) = cursor.next().await {
                    let Ok(message) = message else { continue };
                    let message = open(key, message);
                    let text = message
                        .content
                        .as_deref()
                        .unwrap_or_default()
                        .to_lowercase();

                    if terms.iter().all(|term| text.contains(term))
                        && (!only_links || has_link(&text))
                    {
                        found.push(message);
                        if found.len() as i64 >= limit {
                            break;
                        }
                    }
                }

                Ok(found)
            }
        }
    }

    /// Fetch multiple messages by given IDs
    async fn fetch_messages_by_id(&self, ids: &[String]) -> Result<Vec<Message>> {
        let key = data_key().await;
        self.find_with_options::<_, Message>(
            COL,
            doc! {
                "_id": {
                    "$in": ids
                }
            },
            None,
        )
        .await
        .map(|messages| {
            messages
                .into_iter()
                .map(|message| open(key, message))
                .collect()
        })
        .map_err(|_| create_database_error!("find", COL))
    }

    /// Update a given message with new information
    async fn update_message(
        &self,
        id: &str,
        message: &PartialMessage,
        remove: Vec<FieldsMessage>,
    ) -> Result<()> {
        let mut message = message.clone();
        if let Some(content) = &message.content {
            message.content = Some(data_key().await.encrypt(content, id)?);
        }
        seal(data_key().await, &mut message.embeds, id)?;

        query!(
            self,
            update_one_by_id,
            COL,
            id,
            &message,
            remove.iter().map(|x| x as &dyn IntoDocumentPath).collect(),
            None
        )
        .map(|_| ())
    }

    /// Append information to a given message
    async fn append_message(&self, id: &str, append: &AppendMessage) -> Result<()> {
        let mut query = doc! {};
        let mut embeds = append.embeds.clone();
        seal(data_key().await, &mut embeds, id)?;

        if let Some(embeds) = &embeds {
            if !embeds.is_empty() {
                query.insert(
                    "$push",
                    doc! {
                        "embeds": {
                            "$each": to_bson(embeds)
                                .map_err(|_| create_database_error!("to_bson", "embeds"))?
                        }
                    },
                );
            }
        }

        if query.is_empty() {
            return Ok(());
        }

        self.col::<Document>(COL)
            .update_one(
                doc! {
                    "_id": id
                },
                query,
            )
            .await
            .map(|_| ())
            .map_err(|_| create_database_error!("update_one", COL))
    }

    /// Add a new reaction to a message
    async fn add_reaction(&self, id: &str, emoji: &str, user: &str) -> Result<()> {
        self.col::<Document>(COL)
            .update_one(
                doc! {
                    "_id": id
                },
                doc! {
                    "$addToSet": {
                        format!("reactions.{emoji}"): user
                    }
                },
            )
            .await
            .map(|_| ())
            .map_err(|_| create_database_error!("update_one", COL))
    }

    /// Remove a reaction from a message
    async fn remove_reaction(&self, id: &str, emoji: &str, user: &str) -> Result<()> {
        self.col::<Document>(COL)
            .update_one(
                doc! {
                    "_id": id
                },
                doc! {
                    "$pull": {
                        format!("reactions.{emoji}"): user
                    }
                },
            )
            .await
            .map(|_| ())
            .map_err(|_| create_database_error!("update_one", COL))
    }

    /// Remove reaction from a message
    async fn clear_reaction(&self, id: &str, emoji: &str) -> Result<()> {
        self.col::<Document>(COL)
            .update_one(
                doc! {
                    "_id": id
                },
                doc! {
                    "$unset": {
                        format!("reactions.{emoji}"): 1
                    }
                },
            )
            .await
            .map(|_| ())
            .map_err(|_| create_database_error!("update_one", COL))
    }

    /// Delete a message from the database by its id
    async fn delete_message(&self, id: &str) -> Result<()> {
        query!(self, delete_one_by_id, COL, id).map(|_| ())
    }

    /// Delete messages from a channel by their ids and corresponding channel id
    async fn delete_messages(&self, channel: &str, ids: &[String]) -> Result<()> {
        self.col::<Document>(COL)
            .delete_many(doc! {
                "channel": channel,
                "_id": {
                    "$in": ids
                }
            })
            .await
            .map(|_| ())
            .map_err(|_| create_database_error!("delete_many", COL))
    }

    /// Delete all messages from a specific author in a server from a certain ULID onwards
    async fn delete_messages_by_author_since(
        &self,
        channels: &[String],
        author: &str,
        since: SystemTime,
    ) -> Result<HashMap<String, Vec<String>>> {
        let threshold_ulid = Ulid::from_datetime(since).to_string();

        let filter = doc! {
            "author": author,
            "channel": { "$in": channels },
            "_id": { "$gte": &threshold_ulid }
        };

        let pipeline = vec![
            doc! { "$match": filter.clone() },
            doc! {
                "$project": {
                    "channel": 1_i32,
                    "message_id": "$_id",
                    "attachment_ids": {
                        "$map": {
                            "input": { "$ifNull": ["$attachments", Vec::<bson::Bson>::new()] },
                            "as": "a",
                            "in": "$$a._id"
                        }
                    }
                }
            },
            doc! {
                "$group": {
                    "_id": "$channel",
                    "message_ids": { "$push": "$message_id" },
                    "attachment_ids_nested": { "$push": "$attachment_ids" }
                }
            },
            doc! {
                "$project": {
                    "message_ids": 1_i32,
                    "attachment_ids": {
                        "$reduce": {
                            "input": "$attachment_ids_nested",
                            "initialValue": Vec::<bson::Bson>::new(),
                            "in": { "$setUnion": ["$$value", "$$this"] }
                        }
                    }
                }
            },
        ];

        #[derive(serde::Deserialize)]
        struct AggregatedChannel {
            #[serde(rename = "_id")]
            channel: String,
            message_ids: Vec<String>,
            #[serde(default)]
            attachment_ids: Vec<String>,
        }

        let mut cursor = self
            .col::<Document>(COL)
            .aggregate(pipeline)
            .await
            .map_err(|_| create_database_error!("aggregate", COL))?
            .with_type::<AggregatedChannel>();

        let mut deleted_messages: HashMap<String, Vec<String>> = HashMap::new();
        let mut attachment_ids: HashSet<String> = HashSet::new();

        while let Some(result) = cursor.next().await {
            if let Ok(item) = result {
                for id in item.attachment_ids {
                    attachment_ids.insert(id);
                }
                deleted_messages.insert(item.channel, item.message_ids);
            }
        }

        // Mark attachments as deleted before deleting messages
        if !attachment_ids.is_empty() {
            self.col::<Document>("attachments")
                .update_many(
                    doc! {
                        "_id": {
                            "$in": attachment_ids.into_iter().collect::<Vec<String>>()
                        }
                    },
                    doc! {
                        "$set": {
                            "deleted": true
                        }
                    },
                )
                .await
                .map_err(|_| create_database_error!("update_many", "attachments"))?;
        }

        self.col::<Document>(COL)
            .delete_many(filter)
            .await
            .map_err(|_| create_database_error!("delete_many", COL))?;

        Ok(deleted_messages)
    }

    async fn delete_messages_by_user(&self, user_id: &str) -> Result<()> {
        self.delete_bulk_messages(doc! {
            "author": user_id,
        }).await
    }
}

impl IntoDocumentPath for FieldsMessage {
    fn as_path(&self) -> Option<&'static str> {
        Some(match self {
            FieldsMessage::Pinned => "pinned",
        })
    }
}

impl MongoDb {
    pub async fn delete_bulk_messages(&self, projection: Document) -> Result<()> {
        let mut for_attachments = projection.clone();
        for_attachments.insert(
            "$or",
            ["attachments", "embeds.media", "embeds.thumbnail"]
                .map(|field| doc! { field: { "$exists": true } })
                .to_vec(),
        );

        // Check if there are any attachments we need to delete.
        let message_ids_with_attachments = self
            .find_with_options::<_, DocumentId>(
                COL,
                for_attachments,
                FindOptions::builder()
                    .projection(doc! { "_id": 1_i32 })
                    .build(),
            )
            .await
            .map_err(|_| create_database_error!("find_many", "attachments"))?
            .into_iter()
            .map(|x| x.id)
            .collect::<Vec<String>>();

        // If we found any, mark them as deleted.
        if !message_ids_with_attachments.is_empty() {
            self.col::<Document>("attachments")
                .update_many(
                    doc! {
                        "$or": [
                            { "used_for.id": { "$in": &message_ids_with_attachments } },
                            // files from before `used_for` was added
                            { "message_id": { "$in": &message_ids_with_attachments } },
                        ]
                    },
                    doc! {
                        "$set": {
                            "deleted": true
                        }
                    },
                )
                .await
                .map_err(|_| create_database_error!("update_many", "attachments"))?;
        }

        // And then delete said messages.
        self.col::<Document>(COL)
            .delete_many(projection)
            .await
            .map(|_| ())
            .map_err(|_| create_database_error!("delete_many", COL))
    }
}

#[cfg(test)]
mod tests;
