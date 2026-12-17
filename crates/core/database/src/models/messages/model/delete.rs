use super::*;

#[allow(clippy::disallowed_methods)]
/// Deleting messages
impl Message {
    /// Delete a message
    pub async fn delete(&self, db: &Database) -> Result<()> {
        let file_ids = self
            .attachments
            .iter()
            .flatten()
            .map(|file| file.id.clone())
            .chain(self.embeds.iter().flatten().flat_map(|embed| {
                // pictures that were uploaded for an embed
                let files = match embed {
                    Embed::Text(text) => [text.media.as_ref(), text.thumbnail.as_ref()],
                    _ => [None, None],
                };
                files.into_iter().flatten().map(|file| file.id.clone())
            }))
            .collect::<Vec<_>>();

        if !file_ids.is_empty() {
            db.mark_attachments_as_deleted(&file_ids).await?;
        }

        db.delete_message(&self.id).await?;

        if let Ok(mut channel) = db.fetch_channel(&self.channel).await {
            match &channel {
                Channel::DirectMessage {
                    last_message_id, ..
                }
                | Channel::Group {
                    last_message_id, ..
                }
                | Channel::TextChannel {
                    last_message_id, ..
                } => {
                    if last_message_id.is_some() && last_message_id.as_ref().unwrap() == &self.id {
                        let new_last_message_id =
                            db.fetch_last_message(channel.id()).await.unwrap();

                        db.update_last_messsage_id(channel.id(), new_last_message_id.as_deref())
                            .await?;

                        if new_last_message_id.is_some() {
                            EventV1::ChannelUpdate {
                                id: channel.id().to_string(),
                                data: murphy_models::v0::PartialChannel {
                                    last_message_id: new_last_message_id,
                                    ..Default::default()
                                },
                                clear: vec![],
                            }
                            .p(channel.id().to_string())
                            .await;
                        }
                    }
                }
                _ => (),
            }
        }

        EventV1::MessageDelete {
            id: self.id.clone(),
            channel: self.channel.clone(),
        }
        .p(self.channel.clone())
        .await;
        Ok(())
    }

    /// Bulk delete messages
    /// @returns What has been deleted, the oldest first
    pub async fn bulk_delete(
        db: &Database,
        channel: &str,
        ids: Vec<String>,
    ) -> Result<Vec<Message>> {
        let mut messages = db.fetch_messages_by_id(&ids).await?;
        messages.retain(|message| message.channel == channel);
        messages.sort_by(|a, b| a.id.cmp(&b.id));
        let valid_ids = messages
            .iter()
            .map(|message| message.id.clone())
            .collect::<Vec<String>>();

        db.delete_messages(channel, &valid_ids).await?;
        EventV1::BulkMessageDelete {
            channel: channel.to_string(),
            ids: valid_ids,
        }
        .p(channel.to_string())
        .await;
        Ok(messages)
    }

    /// Bulk delete messages by an author since a given time
    pub async fn bulk_delete_by_author_since(
        db: &Database,
        channels: &[String],
        author: &str,
        since: SystemTime,
    ) -> Result<()> {
        let deleted_groups = db
            .delete_messages_by_author_since(channels, author, since)
            .await?;

        for (channel_id, message_ids) in deleted_groups {
            if !message_ids.is_empty() {
                EventV1::BulkMessageDelete {
                    channel: channel_id.clone(),
                    ids: message_ids,
                }
                .p(channel_id)
                .await;
            }
        }

        Ok(())
    }
}
