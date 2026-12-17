use super::*;

#[allow(clippy::disallowed_methods)]
/// Reactions
impl Message {
    /// Add a reaction to a message
    pub async fn add_reaction(
        &self,
        db: &Database,
        user: &User,
        query: &mut DatabasePermissionQuery<'_>,
        mut emoji: &str,
    ) -> Result<()> {
        emoji = emoji.strip_prefix('\u{200C}').unwrap_or(emoji);
        // Check how many reactions are already on the message
        let config = config().await;
        if self.reactions.len() >= config.features.limits.global.message_reactions
            && !self.reactions.contains_key(emoji)
        {
            return Err(create_error!(InvalidOperation));
        }

        // Check if the emoji is whitelisted
        if !self.interactions.can_use(emoji) {
            return Err(create_error!(InvalidOperation));
        }

        // Check if the emoji is usable by us
        if !Emoji::can_use(db, emoji).await? {
            return Err(create_error!(InvalidOperation));
        }

        // Validate external emoji usage
        if Ulid::from_str(emoji).is_ok() {
            let server_id = query
                .channel_ref()
                .as_ref()
                .and_then(|channel| channel.server().map(str::to_string));

            // Everyone may join a reaction that is already there
            if !self.reactions.contains_key(emoji) {
                Message::check_foreign_emojis(
                    db,
                    server_id.as_deref(),
                    user,
                    &[emoji.to_string()],
                )
                .await?;
            }

            if let Some(server_id) = server_id {
                if Message::any_foreign_emoji(db, &server_id, &[emoji.to_string()]).await? {
                    calculate_channel_permissions(query)
                        .await
                        .throw_if_lacking_channel_permission(
                            ChannelPermission::UseExternalEmojis,
                        )?;
                }
            }
        }

        // Send reaction event
        EventV1::MessageReact {
            id: self.id.to_string(),
            channel_id: self.channel.to_string(),
            user_id: user.id.to_string(),
            emoji_id: emoji.to_string(),
        }
        .p(self.channel.to_string())
        .await;

        // Add emoji
        db.add_reaction(&self.id, emoji, &user.id).await
    }

    /// Remove a reaction from a message
    pub async fn remove_reaction(&self, db: &Database, user: &str, mut emoji: &str) -> Result<()> {
        emoji = emoji.strip_prefix('\u{200C}').unwrap_or(emoji);
        // Check if it actually exists
        let empty = if let Some(users) = self.reactions.get(emoji) {
            if !users.contains(user) {
                return Err(create_error!(NotFound));
            }

            users.len() == 1
        } else {
            return Err(create_error!(NotFound));
        };

        // Send reaction event
        EventV1::MessageUnreact {
            id: self.id.to_string(),
            channel_id: self.channel.to_string(),
            user_id: user.to_string(),
            emoji_id: emoji.to_string(),
        }
        .p(self.channel.to_string())
        .await;

        if empty {
            // If empty, remove the reaction entirely
            db.clear_reaction(&self.id, emoji).await
        } else {
            // Otherwise only remove that one reaction
            db.remove_reaction(&self.id, emoji, user).await
        }
    }

    /// Remove a reaction from a message
    pub async fn clear_reaction(&self, db: &Database, mut emoji: &str) -> Result<()> {
        emoji = emoji.strip_prefix('\u{200C}').unwrap_or(emoji);
        // Send reaction event
        EventV1::MessageRemoveReaction {
            id: self.id.to_string(),
            channel_id: self.channel.to_string(),
            emoji_id: emoji.to_string(),
        }
        .p(self.channel.to_string())
        .await;

        // Write to database
        db.clear_reaction(&self.id, emoji).await
    }
}
