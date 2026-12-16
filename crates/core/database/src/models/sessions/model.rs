use iso8601_timestamp::Timestamp;

use crate::{events::client::EventV1, Database};
use murphy_result::Result;
use sha2::{Digest, Sha256};

auto_derived_partial!(
    /// Session information
    pub struct Session {
        /// Unique Id
        #[serde(rename = "_id")]
        pub id: String,

        /// User Id
        pub user_id: String,

        /// Session token
        pub token: String,

        /// Display name
        pub name: String,

        /// When the session was last logged in
        pub last_seen: Timestamp,

        /// Where the session originated from
        ///
        /// This could be used to differentiate sessions that come from staging/test vs prod, etc.
        #[serde(skip_serializing_if = "Option::is_none")]
        pub origin: Option<String>,

        /// Web Push subscription
        #[serde(skip_serializing_if = "Option::is_none")]
        pub subscription: Option<WebPushSubscription>,
    },
    "PartialSession"
);

auto_derived!(
    /// Web Push subscription
    pub struct WebPushSubscription {
        pub endpoint: String,
        pub p256dh: String,
        pub auth: String,
    }
);

/// Marks a token that is already hashed
const HASHED: &str = "sha256:";

/// What the database keeps instead of a session token
///
/// Someone who gets a copy of the database can't log in with what is in it.
/// Tokens are long and random, so a fast hash is enough.
pub(crate) fn hash_token(token: &str) -> String {
    format!("{HASHED}{:x}", Sha256::digest(token.as_bytes()))
}

/// The hash of a token that may already be one
pub(crate) fn stored_token(token: &str) -> String {
    if token.starts_with(HASHED) {
        token.to_string()
    } else {
        hash_token(token)
    }
}

impl Session {
    /// This session the way it is stored. After it is fetched again it only
    /// knows the hash, which must not be hashed twice.
    pub(crate) fn for_storage(&self) -> Session {
        Session {
            token: stored_token(&self.token),
            ..self.clone()
        }
    }

    /// Save model
    pub async fn save(&self, db: &Database) -> Result<()> {
        db.save_session(self).await
    }

    /// Delete session
    pub async fn delete(self, db: &Database) -> Result<()> {
        // Delete from database
        db.delete_session(&self.id).await?;

        // Create and push event
        EventV1::DeleteSession {
            user_id: self.user_id.clone(),
            session_id: self.id,
        }
        .p(self.user_id)
        .await;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{hash_token, Session};
    use iso8601_timestamp::Timestamp;
    use lapin::{options::ExchangeDeclareOptions, types::FieldTable, ExchangeKind};

    #[tokio::test]
    async fn tokens_are_only_stored_as_hashes() {
        database_test!(|db| async move {
            let session = Session {
                id: "session".to_string(),
                user_id: "user".to_string(),
                token: "token".to_string(),
                name: "Phone".to_string(),
                last_seen: Timestamp::now_utc(),
                origin: None,
                subscription: None,
            };
            session.save(&db).await.unwrap();

            let stored = db.fetch_session_by_token("token").await.unwrap();
            assert_eq!(stored.token, hash_token("token"));

            // what is in the database is no use for logging in
            assert!(db.fetch_session_by_token(&stored.token).await.is_err());

            // saving it again leaves the real token working
            stored.save(&db).await.unwrap();
            assert!(db.fetch_session_by_token("token").await.is_ok());
        });
    }
}
