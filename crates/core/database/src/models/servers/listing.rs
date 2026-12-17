use murphy_models::v0;
use murphy_result::{create_error, Result};

use crate::{Database, DiscoverRequestType, PartialServer, Server, User};

/// People a server needs before it can be in the public list
pub const LISTING_MEMBERS: u32 = 25;
/// Days since it was created
pub const LISTING_DAYS: u32 = 7;
/// Letters in its description
const LISTING_DESCRIPTION: usize = 30;

/// Bit in the flags of servers that belong to the Murphy team
const OFFICIAL: i32 = 1;

impl Server {
    /// Whether this server belongs to the Murphy team
    pub fn is_official(&self) -> bool {
        self.flags.unwrap_or_default() & OFFICIAL != 0
    }

    fn has_proper_description(&self) -> bool {
        self.description
            .as_ref()
            .is_some_and(|text| text.trim().chars().count() >= LISTING_DESCRIPTION)
    }

    /// Whether this server is shown in the public list. Without an icon or a
    /// description it is hidden until it has one again.
    pub fn is_listed(&self) -> bool {
        self.discoverable
            && !self.nsfw
            && self.listing.is_some()
            && self.icon.is_some()
            && self.has_proper_description()
    }

    /// Check what is missing before this server can be in the public list
    pub async fn listing_status(&self, db: &Database) -> Result<v0::ServerListingStatus> {
        let members = db.fetch_member_count(&self.id).await? as u32;
        let days = ulid::Ulid::from_string(&self.id)
            .ok()
            .and_then(|id| id.datetime().elapsed().ok())
            .map(|age| (age.as_secs() / 86_400) as u32)
            .unwrap_or_default();
        let banned = db
            .get_discover_ban(DiscoverRequestType::Server, &self.id)
            .await
            .is_ok();

        let (has_icon, has_description) = (self.icon.is_some(), self.has_proper_description());
        let grown = self.is_official() || (members >= LISTING_MEMBERS && days >= LISTING_DAYS);

        Ok(v0::ServerListingStatus {
            listed: self.is_listed(),
            qualifies: !banned && !self.nsfw && has_icon && has_description && grown,
            banned,
            has_icon,
            has_description,
            members,
            members_needed: LISTING_MEMBERS,
            days,
            days_needed: LISTING_DAYS,
        })
    }

    /// Check a custom address and write it the way we store it
    pub fn sanitise_address(&self, address: &str) -> Result<String> {
        const RESERVED: &[&str] = &[
            "about", "account", "api", "app", "assets", "channel", "discover", "friends", "help",
            "home", "invite", "invites", "legal", "login", "new", "premium", "privacy", "security",
            "server", "servers", "settings", "terms", "undefined", "null", "www",
        ];

        let address = address.trim().to_lowercase();
        let proper = (3..=32).contains(&address.len())
            && address
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            && !address.starts_with('-')
            && !address.ends_with('-')
            && !address.contains("--");

        if !proper
            || (!self.is_official()
                && (RESERVED.contains(&address.as_str())
                    || User::looks_official(&address)
                    || address.split('-').any(User::looks_official)))
        {
            return Err(create_error!(InvalidProperty));
        }

        Ok(address)
    }

    /// Give this server a custom address
    pub async fn set_address(&mut self, db: &Database, address: &str) -> Result<()> {
        if !self.has_premium() {
            return Err(create_error!(PremiumRequired));
        }

        let address = self.sanitise_address(address)?;
        if self.address.as_ref() == Some(&address) {
            return Ok(());
        }

        // invites that people made have random codes, but one could look the same
        if db.fetch_server_by_address(&address).await.is_ok()
            || db.fetch_invite(&address).await.is_ok()
        {
            return Err(create_error!(AddressTaken));
        }

        // the database refuses the second one if two people are equally fast
        self.update(
            db,
            PartialServer {
                address: Some(address),
                ..Default::default()
            },
            vec![],
        )
        .await
        .map_err(|_| create_error!(AddressTaken))
    }
}
