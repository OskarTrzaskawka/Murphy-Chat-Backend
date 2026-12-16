//! Check whether a username is free
//! GET /account/username/<username>
use murphy_database::{Database, User};
use murphy_models::v0;
use murphy_result::{create_error, Result};
use once_cell::sync::Lazy;
use regex::Regex;
use rocket::{serde::json::Json, State};

/// Letters of any alphabet, digits and a few symbols
static RE_USERNAME: Lazy<Regex> = Lazy::new(|| Regex::new(r"^(\p{L}|[\d_.-]){2,32}$").unwrap());

/// Fail unless this is a name that a new user could pick
pub fn check_format(username: &str) -> Result<()> {
    if RE_USERNAME.is_match(username) {
        Ok(())
    } else {
        Err(create_error!(InvalidUsername))
    }
}

/// # Check Username
///
/// Check whether a username is free. If it isn't, similar free names are returned.
#[openapi(tag = "Account")]
#[get("/username/<username>")]
pub async fn check_username(
    db: &State<Database>,
    username: String,
) -> Result<Json<v0::UsernameAvailability>> {
    check_format(&username)?;

    let available = User::is_username_free(db, &username).await?;
    let suggestions = if available {
        vec![]
    } else {
        User::suggest_usernames(db, &username).await?
    };

    Ok(Json(v0::UsernameAvailability {
        available,
        suggestions,
    }))
}

#[cfg(test)]
mod tests {
    use crate::util::test::TestHarness;
    use murphy_models::v0;
    use rocket::http::Status;

    #[rocket::async_test]
    async fn success_free() {
        let harness = TestHarness::new().await;

        let res = harness
            .client
            .get("/auth/account/username/nobody.has.this")
            .dispatch()
            .await;

        assert_eq!(res.status(), Status::Ok);
        let data = res.into_json::<v0::UsernameAvailability>().await.unwrap();
        assert!(data.available);
        assert!(data.suggestions.is_empty());
    }

    #[rocket::async_test]
    async fn success_taken() {
        let harness = TestHarness::new().await;
        let (_, _, user) = harness.new_user().await;

        let res = harness
            .client
            .get(format!("/auth/account/username/{}", user.username))
            .dispatch()
            .await;

        assert_eq!(res.status(), Status::Ok);
        let data = res.into_json::<v0::UsernameAvailability>().await.unwrap();
        assert!(!data.available);
        assert_eq!(data.suggestions.len(), 5);
        assert!(!data.suggestions.contains(&user.username));
    }

    #[rocket::async_test]
    async fn fail_not_a_username() {
        let harness = TestHarness::new().await;

        for name in ["a", "with%20space", "admin"] {
            let res = harness
                .client
                .get(format!("/auth/account/username/{name}"))
                .dispatch()
                .await;

            assert_eq!(res.status(), Status::BadRequest, "{name}");
        }
    }
}
