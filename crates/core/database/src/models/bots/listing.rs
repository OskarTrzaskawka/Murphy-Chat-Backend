use murphy_models::v0;
use murphy_result::Result;

use crate::{Bot, Database, DiscoverRequestType};

/// Servers that have to use a bot before it can be in the public list
pub const LISTING_SERVERS: u32 = 5;

impl Bot {
    /// Whether this bot belongs to the Murphy team
    pub async fn is_official(&self, db: &Database) -> Result<bool> {
        Ok(db.fetch_user(&self.owner).await?.is_team())
    }

    /// Check what is missing before this bot can be in the public list
    pub async fn listing_status(&self, db: &Database) -> Result<v0::BotListingStatus> {
        let servers = db.fetch_all_memberships(&self.id).await?.len() as u32;
        let has_avatar = db.fetch_user(&self.id).await?.avatar.is_some();
        let banned = db
            .get_discover_ban(DiscoverRequestType::Bot, &self.id)
            .await
            .is_ok();
        let grown = servers >= LISTING_SERVERS || self.is_official(db).await?;

        Ok(v0::BotListingStatus {
            listed: self.discoverable && self.public && has_avatar && self.listing.is_some(),
            qualifies: !banned && self.public && has_avatar && grown,
            banned,
            public: self.public,
            has_avatar,
            servers,
            servers_needed: LISTING_SERVERS,
            listing: self.listing.clone(),
        })
    }
}
