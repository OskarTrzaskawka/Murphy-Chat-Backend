//! Encryption of what people write, before it goes into the database
use aes_gcm::{
    aead::{Aead, AeadCore, OsRng, Payload},
    Aes256Gcm, KeyInit, Nonce,
};
use async_lock::OnceCell;
use base64::{prelude::BASE64_STANDARD, Engine};
use murphy_config::config;
use murphy_result::Result;
use sha2::{Digest, Sha256};

/// Marks text that is encrypted. The number is the version of the format.
const PREFIX: &str = "enc1:";
const NONCE_LENGTH: usize = 12;

static KEY: OnceCell<DataKey> = OnceCell::new();

/// Key for text in the database (AES-256-GCM)
///
/// It is made from `files.encryption_key`, which is not in the database. Without
/// it a copy of the database doesn't show any messages.
pub struct DataKey(Aes256Gcm);

/// Load the key from the configuration
pub async fn data_key() -> &'static DataKey {
    KEY.get_or_init(|| async { DataKey::new(&config().await.files.encryption_key) })
        .await
}

impl DataKey {
    fn new(secret: &str) -> DataKey {
        // not the same key as for files, each is used for one thing only
        let key = Sha256::new()
            .chain_update(b"murphy chat database v1:")
            .chain_update(secret.as_bytes())
            .finalize();

        DataKey(Aes256Gcm::new(&key))
    }

    /// Whether text is already encrypted
    pub fn is_encrypted(text: &str) -> bool {
        text.starts_with(PREFIX)
    }

    /// Encrypt text
    /// @param owner Id of what it belongs to, it can't be moved anywhere else
    pub fn encrypt(&self, text: &str, owner: &str) -> Result<String> {
        let nonce = Aes256Gcm::generate_nonce(&mut OsRng);
        let mut data = nonce.to_vec();
        data.extend(
            self.0
                .encrypt(
                    &nonce,
                    Payload {
                        msg: text.as_bytes(),
                        aad: owner.as_bytes(),
                    },
                )
                .map_err(|_| create_error!(InternalError))?,
        );

        Ok(format!("{PREFIX}{}", BASE64_STANDARD.encode(data)))
    }

    /// Decrypt text. What was never encrypted stays as it is.
    pub fn decrypt(&self, text: &str, owner: &str) -> String {
        let Some(encoded) = text.strip_prefix(PREFIX) else {
            return text.to_string();
        };

        BASE64_STANDARD
            .decode(encoded)
            .ok()
            .filter(|data| data.len() > NONCE_LENGTH)
            .and_then(|data| {
                let (nonce, msg) = data.split_at(NONCE_LENGTH);
                self.0
                    .decrypt(
                        Nonce::from_slice(nonce),
                        Payload {
                            msg,
                            aad: owner.as_bytes(),
                        },
                    )
                    .ok()
            })
            .and_then(|data| String::from_utf8(data).ok())
            .unwrap_or_else(|| {
                // one damaged text must not hide everything around it
                log::error!("Could not decrypt the text of {owner}");
                String::new()
            })
    }
}

#[cfg(test)]
mod tests {
    use super::DataKey;

    #[test]
    fn text_only_opens_with_its_key_and_owner() {
        let key = DataKey::new("secret");
        let text = "Zażółć gęślą jaźń 🔒";
        let stored = key.encrypt(text, "message").unwrap();

        assert!(DataKey::is_encrypted(&stored));
        assert!(!stored.contains("gęślą"));
        assert_ne!(stored, key.encrypt(text, "message").unwrap());

        assert_eq!(key.decrypt(&stored, "message"), text);
        assert_eq!(key.decrypt(&stored, "another message"), "");
        assert_eq!(DataKey::new("other").decrypt(&stored, "message"), "");

        // from before messages were encrypted
        assert_eq!(key.decrypt("hello", "message"), "hello");
        assert_eq!(key.decrypt("", "message"), "");
    }
}
