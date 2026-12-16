//! Verify an account with the code from the email
//! POST /account/verify_code
use iso8601_timestamp::Timestamp;
use murphy_database::{util::email::normalise_email, Database, EmailVerification, MFATicket};
use murphy_models::v0;
use murphy_result::{create_error, Result};
use rocket::{serde::json::Json, State};

/// # Verify Code
///
/// Finish signing up with the code from the email. Wrong codes lock the account for a while.
#[openapi(tag = "Account")]
#[post("/verify_code", data = "<data>")]
pub async fn verify_code(
    db: &State<Database>,
    data: Json<v0::DataVerifyCode>,
) -> Result<Json<v0::ResponseVerify>> {
    let data = data.into_inner();

    // An unknown email gets the same answer as a wrong code
    let mut account = db
        .fetch_account_by_normalised_email(&normalise_email(data.email))
        .await?
        .ok_or_else(|| create_error!(InvalidToken))?;

    let valid = match &account.verification {
        EmailVerification::Pending { token, expiry } => {
            token == data.code.trim() && *expiry > Timestamp::now_utc()
        }
        _ => return Err(create_error!(InvalidToken)),
    };

    // Six digits could be guessed without a limit
    if let Some(lockout) = &account.lockout {
        if let Some(expiry) = lockout.expiry {
            if expiry > Timestamp::now_utc() {
                return Err(create_error!(LockedOut));
            }
        }
    }

    if !valid {
        db.bump_lockout_count(&account.id).await?;
        return Err(create_error!(InvalidToken));
    }

    account.verification = EmailVerification::Verified;
    account.lockout = None;
    account.create_pending_user(db).await;
    account.save(db).await?;

    let mut ticket = MFATicket::new(account.id.to_string(), false);
    ticket.authorised = true;
    ticket.save(db).await?;

    Ok(Json(v0::ResponseVerify::WithTicket {
        ticket: ticket.into(),
    }))
}

#[cfg(test)]
mod tests {
    use crate::util::test::TestHarness;
    use iso8601_timestamp::{Duration, Timestamp};
    use murphy_database::{Account, EmailVerification};
    use murphy_models::v0;
    use murphy_result::{Error, ErrorType};
    use rocket::http::{ContentType, Status};

    async fn pending_account(harness: &TestHarness, email: &str, seconds: i64) -> Account {
        let mut account = Account::new(&harness.db, email.into(), "valid password".into(), false)
            .await
            .unwrap();

        account.pending_username = Some("signedup".into());
        account.verification = EmailVerification::Pending {
            token: "123456".into(),
            expiry: Timestamp::now_utc() + Duration::seconds(seconds),
        };
        account.save(&harness.db).await.unwrap();
        account
    }

    #[rocket::async_test]
    async fn success() {
        let harness = TestHarness::new().await;
        let account = pending_account(&harness, "verify_code@validemail.com", 100).await;

        let res = harness
            .client
            .post("/auth/account/verify_code")
            .header(ContentType::JSON)
            .body(json!({ "email": account.email, "code": "123456" }).to_string())
            .dispatch()
            .await;

        assert_eq!(res.status(), Status::Ok);
        assert!(matches!(
            res.into_json::<v0::ResponseVerify>().await.unwrap(),
            v0::ResponseVerify::WithTicket { .. }
        ));

        // The user exists already, so nobody has to pick a name again
        let user = harness.db.fetch_user(&account.id).await.unwrap();
        assert_eq!(user.username, "signedup");
    }

    #[rocket::async_test]
    async fn fail_expired() {
        let harness = TestHarness::new().await;
        let account = pending_account(&harness, "verify_code_late@validemail.com", -1).await;

        let res = harness
            .client
            .post("/auth/account/verify_code")
            .header(ContentType::JSON)
            .body(json!({ "email": account.email, "code": "123456" }).to_string())
            .dispatch()
            .await;

        assert_eq!(res.status(), Status::Unauthorized);
    }

    #[rocket::async_test]
    async fn fail_guessing() {
        let harness = TestHarness::new().await;
        let account = pending_account(&harness, "verify_code_guess@validemail.com", 100).await;

        for _ in 0..3 {
            let res = harness
                .client
                .post("/auth/account/verify_code")
                .header(ContentType::JSON)
                .body(json!({ "email": account.email, "code": "000000" }).to_string())
                .dispatch()
                .await;

            assert_eq!(res.status(), Status::Unauthorized);
        }

        // Even the right code has to wait now
        let res = harness
            .client
            .post("/auth/account/verify_code")
            .header(ContentType::JSON)
            .body(json!({ "email": account.email, "code": "123456" }).to_string())
            .dispatch()
            .await;

        assert!(matches!(
            res.into_json::<Error>().await.unwrap().error_type,
            ErrorType::LockedOut
        ));
    }
}
