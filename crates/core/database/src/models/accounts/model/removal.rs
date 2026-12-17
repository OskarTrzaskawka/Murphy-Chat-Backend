use super::*;

/// Closing accounts
impl Account {
    /// Delete all sessions for an account
    pub async fn delete_all_sessions(
        &self,
        db: &Database,
        exclude_session_id: Option<String>,
    ) -> Result<()> {
        db.delete_all_sessions(&self.id, exclude_session_id.clone())
            .await?;

        // Create and push event
        EventV1::DeleteAllSessions {
            user_id: self.id.clone(),
            exclude_session_id,
        }
        .p(self.id.clone())
        .await;

        Ok(())
    }

    /// Disable an account
    pub async fn disable(&mut self, db: &Database) -> Result<()> {
        self.disabled = true;
        self.delete_all_sessions(db, None).await?;
        self.save(db).await?;

        publish_account_event(v0::AccountEvent::Disabled {
            user_id: self.id.clone(),
        })
        .await;

        Ok(())
    }

    /// Schedule an account for deletion
    pub async fn schedule_deletion(&mut self, db: &Database) -> Result<()> {
        let after = Timestamp::now_utc()
            .checked_add(Duration::weeks(1))
            .unwrap();
        self.deletion = Some(DeletionInfo::Scheduled { after });

        self.disable(db).await?;

        publish_account_event(v0::AccountEvent::DeletionScheduled {
            user_id: self.id.clone(),
            after,
        })
        .await;

        Ok(())
    }

    /// Removes all information from the account and marks it as fully deleted
    pub async fn mark_deleted(&mut self, db: &Database) -> Result<()> {
        self.email = format!("Deleted User {}", &self.id);
        self.email_normalised = format!("Deleted User {}", &self.id);
        self.deletion = Some(DeletionInfo::Deleted);

        self.save(db).await?;

        publish_account_event(v0::AccountEvent::Deleted {
            user_id: self.id.clone(),
        })
        .await;

        Ok(())
    }
}
