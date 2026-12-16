use reqwest::Client;
use sha1::Digest;
use std::{collections::HashSet, sync::LazyLock};

use murphy_config::config;
use murphy_result::{Result, ToMurphyError};

static CLIENT: LazyLock<Client> = LazyLock::new(Client::new);
/// Argon2id with more memory and passes than OWASP asks for
static ARGON_CONFIG: LazyLock<argon2::Config<'static>> = LazyLock::new(|| argon2::Config {
    variant: argon2::Variant::Argon2id,
    version: argon2::Version::Version13,
    mem_cost: 47_104,
    time_cost: 2,
    lanes: 1,
    ..Default::default()
});
static ARGON_PREFIX: &str = "$argon2id$v=19$m=47104,t=2,p=1$";
static TOP_100K_COMPROMISED: LazyLock<HashSet<String>> = LazyLock::new(|| {
    include_str!("../../assets/pwned100k.txt")
        .split('\n')
        .map(|x| x.into())
        .collect()
});

#[derive(Deserialize)]
struct EasyPwnedResult {
    secure: bool,
}

/// Hash a password using argon2
pub fn hash_password(plaintext_password: String) -> Result<String> {
    argon2::hash_encoded(
        plaintext_password.as_bytes(),
        nanoid::nanoid!(24).as_bytes(),
        &ARGON_CONFIG,
    )
    .to_internal_error()
}

/// Whether a hash was made with older settings
pub fn is_outdated(hash: &str) -> bool {
    !hash.starts_with(ARGON_PREFIX)
}

/// Take as long as checking a real password, so the time it takes doesn't show
/// whether an account exists
pub fn pretend_to_verify(plaintext_password: &str) {
    static HASH: LazyLock<String> =
        LazyLock::new(|| hash_password(nanoid::nanoid!(24)).unwrap_or_default());
    argon2::verify_encoded(&HASH, plaintext_password.as_bytes()).ok();
}

pub async fn assert_safe(password: &str) -> Result<()> {
    // Make sure the password is long enough.
    if password.len() < 8 {
        return Err(create_error!(ShortPassword));
    }

    let config = config().await;

    if !config.api.security.easypwned.is_empty() {
        let mut hasher = sha1::Sha1::new();
        hasher.update(password);
        let pwd_hash = hasher.finalize();

        let result = match CLIENT
            .get(format!(
                "{}/hash/{pwd_hash:#02x}",
                &config.api.security.easypwned
            ))
            .send()
            .await
        {
            Ok(response) => match response.json::<EasyPwnedResult>().await {
                Ok(result) => Ok(result.secure),
                Err(e) => Err(e),
            },
            Err(e) => Err(e),
        };

        if let Err(e) = &result {
            murphy_config::capture_error(e);
        } else if result.is_ok_and(|b| b) {
            return Ok(());
        }
    };

    if TOP_100K_COMPROMISED.contains(password) {
        return Err(create_error!(CompromisedPassword));
    };

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{hash_password, is_outdated};

    #[test]
    fn hashes_use_the_current_settings() {
        let hash = hash_password("password".to_string()).unwrap();
        assert!(!is_outdated(&hash));
        assert!(argon2::verify_encoded(&hash, b"password").unwrap());

        // what we used before still works, and gets replaced
        let old = argon2::hash_encoded(
            b"password",
            b"some long salt",
            &argon2::Config {
                variant: argon2::Variant::Argon2i,
                mem_cost: 4096,
                time_cost: 3,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(is_outdated(&old));
        assert!(argon2::verify_encoded(&old, b"password").unwrap());
    }
}
