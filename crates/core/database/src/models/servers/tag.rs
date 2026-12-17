use iso8601_timestamp::Timestamp;
use murphy_models::v0;
use murphy_result::{create_error, Result};

use crate::{Database, FieldsServer, FieldsUser, PartialServer, PartialUser, Server, User, UserTag};

/// Pictures that a tag can have, the website draws them
const ICONS: &[&str] = &[
    "sword", "shield", "crown", "heart", "star", "flame", "drop", "leaf", "bolt", "moon", "sun",
    "skull", "ghost", "paw", "gem", "rocket", "mushroom", "note", "gamepad", "snowflake",
];

impl Server {
    /// Check a tag and write it the way we store it
    fn sanitise_tag(&self, tag: v0::ServerTag) -> Result<v0::ServerTag> {
        let text = tag.text.trim().to_string();
        let colour = tag.colour.to_lowercase();
        let proper = (2..=4).contains(&text.chars().count())
            && text.chars().all(char::is_alphanumeric)
            && ICONS.contains(&tag.icon.as_str())
            && colour.len() == 7
            && colour.starts_with('#')
            && colour.bytes().skip(1).all(|byte| byte.is_ascii_hexdigit());

        if !proper || (!self.is_official() && User::looks_official(&text)) {
            return Err(create_error!(InvalidProperty));
        }

        Ok(v0::ServerTag {
            text,
            icon: tag.icon,
            colour,
        })
    }

    /// Give this server a tag, everybody who wears it gets the new one
    pub async fn set_tag(&mut self, db: &Database, tag: v0::ServerTag) -> Result<()> {
        if !self.has_premium() {
            return Err(create_error!(PremiumRequired));
        }

        let tag = self.sanitise_tag(tag)?;
        self.update(
            db,
            PartialServer {
                tag: Some(tag),
                ..Default::default()
            },
            vec![],
        )
        .await?;
        self.refresh_worn_tags(db).await
    }

    /// Take the tag away, also from everybody who wears it
    pub async fn remove_tag(&mut self, db: &Database) -> Result<()> {
        self.update(db, PartialServer::default(), vec![FieldsServer::Tag])
            .await?;
        self.refresh_worn_tags(db).await
    }

    /// What somebody who wears the tag of this server gets
    fn worn_tag(&self) -> Option<UserTag> {
        let tag = self.tag.clone()?;
        Some(UserTag {
            server: self.id.clone(),
            text: tag.text,
            icon: tag.icon,
            colour: tag.colour,
            until: self.premium_until?,
        })
    }

    /// Bring everybody who wears the tag in line with it
    pub async fn refresh_worn_tags(&self, db: &Database) -> Result<()> {
        db.replace_worn_tags(&self.id, self.worn_tag().as_ref())
            .await
    }
}

impl User {
    /// Wear the tag of a server
    pub async fn wear_tag(&mut self, db: &Database, server: &Server) -> Result<()> {
        if self.bot.is_some() {
            return Err(create_error!(IsBot));
        }
        if !server.has_premium() {
            return Err(create_error!(PremiumRequired));
        }
        // the same answer for every server that they are not in
        db.fetch_member(&server.id, &self.id).await?;

        let tag = server.worn_tag().ok_or_else(|| create_error!(NotFound))?;
        self.update(
            db,
            PartialUser {
                tag: Some(tag),
                ..Default::default()
            },
            vec![],
        )
        .await
    }

    /// Stop wearing the tag of a server, for example after leaving it
    pub async fn take_off_tag(db: &Database, user_id: &str, server_id: &str) -> Result<()> {
        let mut user = db.fetch_user(user_id).await?;
        if user.tag.as_ref().is_some_and(|tag| tag.server == server_id) {
            user.update(db, PartialUser::default(), vec![FieldsUser::Tag])
                .await?;
        }
        Ok(())
    }

    /// Tag that others see, which is gone once the server has no Premium
    pub fn active_tag(&self) -> Option<v0::UserTag> {
        self.tag
            .clone()
            .filter(|tag| tag.until > Timestamp::now_utc())
            .map(Into::into)
    }
}

impl From<UserTag> for v0::UserTag {
    fn from(tag: UserTag) -> Self {
        v0::UserTag {
            server: tag.server,
            text: tag.text,
            icon: tag.icon,
            colour: tag.colour,
        }
    }
}
