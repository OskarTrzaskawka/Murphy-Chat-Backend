use super::*;

#[allow(clippy::disallowed_methods)]
/// What a message may contain
impl Message {
    /// Collect custom emoji IDs used in message content and embed text
    pub fn collect_emojis(content: Option<&str>, embeds: &[SendableEmbed]) -> HashSet<String> {
        let embed_text = embeds
            .iter()
            .flat_map(|embed| [embed.title.as_deref(), embed.description.as_deref()])
            .flatten();

        content
            .into_iter()
            .chain(embed_text)
            .flat_map(|text| murphy_parser::parse_message(text).emojis)
            .collect()
    }

    /// Ensure the given emoji IDs may be used in this channel with these permissions
    pub async fn validate_external_emojis(
        db: &Database,
        channel: &Channel,
        permissions: &PermissionValue,
        emoji_ids: &[String],
    ) -> Result<()> {
        if let Some(server_id) = channel.server()
            && Message::any_foreign_emoji(db, server_id, emoji_ids).await?
        {
            permissions
                .throw_if_lacking_channel_permission(ChannelPermission::UseExternalEmojis)?;
        }

        Ok(())
    }

    /// Emoji from other servers are part of Murphy Premium
    ///
    /// Private channels have no emoji of their own, so there it is all of them.
    pub async fn check_foreign_emojis(
        db: &Database,
        server_id: Option<&str>,
        user: &User,
        emoji_ids: &[String],
    ) -> Result<()> {
        if emoji_ids.is_empty() || user.bot.is_some() || user.has_premium().await {
            return Ok(());
        }

        if Message::any_foreign_emoji(db, server_id.unwrap_or_default(), emoji_ids).await? {
            return Err(create_error!(PremiumRequired));
        }

        Ok(())
    }

    /// Check whether any of the given emoji IDs belong to a server other than `server_id`
    pub(super) async fn any_foreign_emoji(
        db: &Database,
        server_id: &str,
        emoji_ids: &[String],
    ) -> Result<bool> {
        if emoji_ids.is_empty() {
            return Ok(false);
        }

        let resolved = db.fetch_emojis(emoji_ids).await.map_err(|e| {
            murphy_config::capture_error(&e);
            create_database_error!("find", "emojis")
        })?;

        Ok(resolved
            .iter()
            .any(|e| matches!(&e.parent, EmojiParent::Server { id } if id.as_str() != server_id)))
    }

    /// Validate the sum of content of a message is under threshold
    pub fn validate_sum(
        content: &Option<String>,
        embeds: &[SendableEmbed],
        max_length: usize,
    ) -> Result<()> {
        let mut running_total = 0;
        if let Some(content) = content {
            running_total += content.len();
        }

        for embed in embeds {
            for text in [&embed.description, &embed.footer].into_iter().flatten() {
                running_total += text.len();
            }
        }

        if running_total <= max_length {
            Ok(())
        } else {
            Err(create_error!(PayloadTooLarge))
        }
    }
}
