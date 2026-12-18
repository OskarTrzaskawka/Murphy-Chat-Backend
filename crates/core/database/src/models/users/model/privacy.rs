use super::*;

/// How many people may answer somebody who doesn't take messages from strangers
const MAX_REPLIES: usize = 200;

#[allow(clippy::disallowed_methods)]
/// Who may get in touch with a user
impl User {
    /// Whether somebody may ask this user to be friends
    pub async fn accepts_requests_from(&self, db: &Database, other: &User) -> Result<bool> {
        match self.privacy.as_ref().map(|privacy| &privacy.requests) {
            None | Some(RequestPrivacy::Everyone) => Ok(true),
            Some(RequestPrivacy::Nobody) => Ok(false),
            Some(RequestPrivacy::Mutual) => {
                let share_a_friend = other.relations.iter().flatten().any(|relation| {
                    relation.status == RelationshipStatus::Friend
                        && self.relationship_with(&relation.id) == RelationshipStatus::Friend
                });
                Ok(share_a_friend || other.shares_server_with(db, &self.id).await?)
            }
        }
    }

    /// Whether both are in the same server. An open private chat isn't enough here, unlike in
    /// `has_mutual_connection`, or people could keep writing after they stopped being friends.
    pub async fn shares_server_with(&self, db: &Database, other: &str) -> Result<bool> {
        Ok(!db
            .fetch_mutual_server_ids(&self.id, other)
            .await?
            .is_empty())
    }

    /// Remember that this user wrote to a stranger, who may answer from now on
    pub async fn allow_reply(&mut self, db: &Database, other: &User) -> Result<()> {
        if self.is_friends_with(&other.id) || self.bot.is_some() || other.bot.is_some() {
            return Ok(());
        }

        let mut privacy = self.privacy.clone().unwrap_or_default();
        if privacy.messages == MessagePrivacy::Everyone || privacy.replies.contains(&other.id) {
            return Ok(());
        }
        if privacy.replies.len() >= MAX_REPLIES {
            privacy.replies.remove(0);
        }
        privacy.replies.push(other.id.clone());
        self.save_privacy(db, privacy).await
    }

    /// Nobody may answer anymore after they were blocked or stopped being a friend
    pub(super) async fn forget_reply(&mut self, db: &Database, other: &str) -> Result<()> {
        match &self.privacy {
            Some(privacy) if privacy.replies.iter().any(|id| id == other) => {
                let mut privacy = privacy.clone();
                privacy.replies.retain(|id| id != other);
                self.save_privacy(db, privacy).await
            }
            _ => Ok(()),
        }
    }

    /// No event, others must not see this
    async fn save_privacy(&mut self, db: &Database, privacy: UserPrivacy) -> Result<()> {
        let partial = PartialUser {
            privacy: Some(privacy),
            ..Default::default()
        };
        db.update_user(&self.id, &partial, vec![]).await?;
        self.privacy = partial.privacy;
        Ok(())
    }
}
