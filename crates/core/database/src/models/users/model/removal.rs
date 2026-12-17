use super::*;

#[allow(clippy::disallowed_methods)]
/// Suspending and deleting people
impl User {
    /// Suspend the user
    ///
    /// - If a duration is specified, the user will be automatically unsuspended after the given time.
    /// - If a reason is specified, an email will be sent.
    pub async fn suspend(
        &mut self,
        db: &Database,
        duration_days: Option<usize>,
        reason: Option<Vec<String>>,
    ) -> Result<()> {
        let mut account = db.fetch_account(&self.id).await?;

        account.disable(db).await?;

        account.delete_all_sessions(db, None).await?;

        let suspended_until = duration_days.and_then(|dur| {
            Timestamp::now_utc().checked_add(iso8601_timestamp::Duration::days(dur as i64))
        });

        self.update(
            db,
            PartialUser {
                flags: Some(UserFlags::SuspendedUntil as i32),
                suspended_until,
                ..Default::default()
            },
            vec![],
        )
        .await?;

        crate::amqp::publish_account_event(v0::AccountEvent::Suspended {
            user_id: self.id.clone(),
            until: suspended_until,
        })
        .await;

        if let Some(reason) = reason {
            let config = config().await;

            if !config.api.smtp.host.is_empty() {
                let templates = email_templates(Default::default()).await;

                send_email(
                    &config.api.smtp,
                    account.email.clone(),
                    &templates.suspension,
                    json!({
                        "email": account.email,
                        "list": reason.join(", "),
                        "duration": duration_days,
                        "duration_display": if duration_days.is_some() {
                            "block"
                        } else {
                            "none"
                        }
                    }),
                )
                .map_err(|_| create_error!(InternalError))?;
            }
        }

        Ok(())
    }

    /// Unsuspend the user
    pub async fn unsuspend(&mut self, db: &Database) -> Result<()> {
        let mut account = db.fetch_account(&self.id).await?;
        account.disabled = false;
        account.save(db).await?;

        self.update(
            db,
            PartialUser {
                flags: Some(0),
                ..Default::default()
            },
            vec![FieldsUser::Suspension],
        )
        .await
    }

    /// Permanently ban the user
    ///
    /// - If a reason is specified, an email will be sent.
    pub async fn ban(&mut self, _db: &Database, _reason: Option<String>) -> Result<()> {
        // Send ban email (if reason provided)
        unimplemented!()
    }

    /// Mark as deleted
    pub async fn mark_deleted(&mut self, db: &Database) -> Result<()> {
        self.update(
            db,
            PartialUser {
                username: Some(format!("Deleted User {}", self.id)),
                discriminator: Some("0000".to_string()),
                flags: Some(2),
                relations: Some(Vec::new()),
                ..Default::default()
            },
            vec![
                FieldsUser::Avatar,
                FieldsUser::StatusText,
                FieldsUser::StatusPresence,
                FieldsUser::ProfileContent,
                FieldsUser::ProfileBackground,
                FieldsUser::Suspension,
            ],
        )
        .await
    }

    /// Removes user from all joined groups
    pub async fn remove_from_all_groups(&self, db: &Database) -> Result<()> {
        let mut generator = db.find_group_message_channels(&self.id).await?;

        while let Some(groups) = generator.next_n(100).await? {
            let ids = groups
                .into_iter()
                .map(|channel| channel.id().to_string())
                .collect();

            db.remove_user_from_groups(ids, &self.id).await?;
        }

        Ok(())
    }

    /// Deletes the user along with:
    /// - deletes owned bots, servers and messages
    /// - removes user from all groups
    /// - clears relationships
    pub async fn delete(&mut self, db: &Database) -> Result<()> {
        for bot in db.fetch_bots_by_user(&self.id).await? {
            bot.delete(db).await?;
        }

        for server in db.fetch_owned_servers(&self.id).await? {
            server.delete(db).await?;
        }

        self.remove_from_all_groups(db).await?;
        db.clear_memberships(&self.id).await?;
        self.clear_relationships(db).await?;
        db.delete_messages_by_user(&self.id).await?;
        self.mark_deleted(db).await?;

        Ok(())
    }
}
