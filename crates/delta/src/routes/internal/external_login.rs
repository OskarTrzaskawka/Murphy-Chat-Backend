use murphy_config::config;
use murphy_database::{
    Account, Database, DeletionInfo, EmailVerification, MFATicket, PartialUser, User,
    util::{
        email::{normalise_email, validate_email},
        password::hash_password,
    },
};
use murphy_models::v0;
use murphy_result::{ErrorType, Result, create_error};
use rocket::{State, serde::json::Json};

use crate::util::entitlement_issuer::EntitlementIssuer;

/// # External Login
///
/// Log someone in who has proven who they are to another service of ours,
/// for example with Discord. Creates their account the first time.
///
/// Only issuers listed in api.entitlements.login_issuers may do this.
///
/// This is intentionally left out of the OpenAPI docs.
#[post("/login", data = "<data>")]
pub async fn external_login(
    db: &State<Database>,
    issuer: EntitlementIssuer,
    data: Json<v0::DataExternalLogin>,
) -> Result<Json<v0::ResponseLogin>> {
    let config = config().await;
    if !config.api.entitlements.login_issuers.contains(&issuer.0) {
        return Err(create_error!(NotAuthenticated));
    }

    let data = data.into_inner();
    let account = if let Some(id) = &data.account_id {
        let account = db
            .fetch_account(id)
            .await
            .map_err(|error| match error.error_type {
                ErrorType::NotFound => create_error!(UnknownUser),
                _ => error,
            })?;

        if let Some(DeletionInfo::Deleted) = account.deletion {
            return Err(create_error!(UnknownUser));
        }

        account
    } else {
        sign_up(db, &data).await?
    };

    if account.disabled {
        return Ok(Json(v0::ResponseLogin::Disabled {
            user_id: account.id,
        }));
    }

    // Two-step verification still counts, it protects the chat account itself
    if account.mfa.is_active() {
        let mut ticket = MFATicket::new(account.id, false);
        ticket.populate(&account.mfa).await;
        ticket.save(db).await?;

        return Ok(Json(v0::ResponseLogin::MFA {
            ticket: ticket.token,
            allowed_methods: account
                .mfa
                .get_methods()
                .into_iter()
                .map(Into::into)
                .collect(),
        }));
    }

    let name = data.friendly_name.unwrap_or_else(|| "Unknown".to_string());
    Ok(Json(v0::ResponseLogin::Success(
        account.create_session(db, name).await?.into(),
    )))
}

/// Create an account for an email address that the other service has verified
async fn sign_up(db: &Database, data: &v0::DataExternalLogin) -> Result<Account> {
    let email = data
        .email
        .clone()
        .ok_or_else(|| create_error!(InvalidOperation))?;
    validate_email(&email)?;

    let existing = db
        .fetch_account_by_normalised_email(&normalise_email(email.clone()))
        .await?;

    // Nobody knows this password, people can set their own with a password reset
    let password = nanoid::nanoid!(64);

    let account = match existing {
        // Someone started signing up with this address but never confirmed it.
        // Their password must stop working, it may not be the same person.
        Some(mut account) if matches!(account.verification, EmailVerification::Pending { .. }) => {
            account.password = hash_password(password)?;
            account.verification = EmailVerification::Verified;
            account.pending_username = None;
            account.lockout = None;
            account.save(db).await?;
            account
        }
        // The owner has to connect the accounts themselves, after logging in
        Some(_) => return Err(create_error!(InvalidCredentials)),
        None => {
            if config().await.api.registration.invite_only {
                return Err(create_error!(MissingInvite));
            }

            Account::new(db, email, password, false).await?
        }
    };

    if db.fetch_user(&account.id).await.is_err() {
        // Without a free name they simply pick one after logging in
        if let Some(username) = free_username(db, data.username.as_deref().unwrap_or("")).await {
            let profile = PartialUser {
                display_name: data
                    .display_name
                    .clone()
                    .filter(|name| (2..=32).contains(&name.chars().count()))
                    .filter(|name| !User::looks_official(name)),
                ..Default::default()
            };

            if let Err(error) = User::create(db, username, account.id.clone(), profile).await {
                log::warn!("Could not create the user for an external login: {error:?}");
            }
        }
    }

    Ok(account)
}

/// The same name as in the other service, or one like it
async fn free_username(db: &Database, wanted: &str) -> Option<String> {
    let mut name: String = wanted
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '-'))
        .take(32)
        .collect();
    if name.chars().count() < 2 {
        name = "user".to_string();
    }

    if let Ok(true) = User::is_username_free(db, &name).await {
        return Some(name);
    }

    // Nothing like a name that only we may use works either
    if User::looks_official(&name) {
        name = "user".to_string();
    }

    User::suggest_usernames(db, &name)
        .await
        .ok()?
        .into_iter()
        .next()
}

#[cfg(test)]
mod test {
    use murphy_database::{Account, MFATicket, Totp};
    use murphy_models::v0;
    use rocket::http::{Header, Status};
    use rocket::local::asynchronous::LocalResponse;

    use crate::{rocket, util::test::TestHarness};

    static SECRET: &str = "test-entitlements-secret";

    async fn login<'a>(
        harness: &'a TestHarness,
        secret: &str,
        body: serde_json::Value,
    ) -> LocalResponse<'a> {
        harness
            .client
            .post("/internal/login")
            .header(Header::new("Authorization", format!("Bearer {secret}")))
            .json(&body)
            .dispatch()
            .await
    }

    #[rocket::async_test]
    async fn creates_the_account_once() {
        let harness = TestHarness::new().await;
        let response = login(
            &harness,
            SECRET,
            json!({ "email": "kuba@validemail.com", "username": "kuba.gra", "display_name": "Kuba" }),
        )
        .await;
        assert_eq!(response.status(), Status::Ok);
        let v0::ResponseLogin::Success(session) = response.into_json().await.unwrap() else {
            panic!("no session");
        };

        let user = harness.db.fetch_user(&session.user_id).await.unwrap();
        assert_eq!(user.username, "kuba.gra");
        assert_eq!(user.display_name.as_deref(), Some("Kuba"));

        // the address is in use now, so only the linked account id works
        let again = login(&harness, SECRET, json!({ "email": "kuba@validemail.com" })).await;
        assert_eq!(again.status(), Status::Unauthorized);
        let linked = login(&harness, SECRET, json!({ "account_id": session.user_id })).await;
        assert_eq!(linked.status(), Status::Ok);
    }

    #[rocket::async_test]
    async fn taken_name_gets_a_similar_one() {
        let harness = TestHarness::new().await;
        for email in ["a@validemail.com", "b@validemail.com"] {
            let response =
                login(&harness, SECRET, json!({ "email": email, "username": "zuza" })).await;
            let v0::ResponseLogin::Success(session) = response.into_json().await.unwrap() else {
                panic!("no session");
            };
            let user = harness.db.fetch_user(&session.user_id).await.unwrap();
            assert!(user.username.contains("zuza"));
            assert_eq!(user.username == "zuza", email.starts_with('a'));
        }
    }

    #[rocket::async_test]
    async fn unconfirmed_sign_up_loses_its_password() {
        let harness = TestHarness::new().await;
        Account::new(
            &harness.db,
            "ola@validemail.com".into(),
            "password_insecure".into(),
            true,
        )
        .await
        .unwrap();

        let response =
            login(&harness, SECRET, json!({ "email": "ola@validemail.com", "username": "ola1" }))
                .await;
        let v0::ResponseLogin::Success(session) = response.into_json().await.unwrap() else {
            panic!("no session");
        };
        let account = harness.db.fetch_account(&session.user_id).await.unwrap();
        assert!(account.verify_password("password_insecure").is_err());
    }

    #[rocket::async_test]
    async fn two_step_verification_is_not_skipped() {
        let harness = TestHarness::new().await;
        let (mut account, _, _) = harness.new_user().await;
        account.mfa.totp_token = Totp::Enabled {
            secret: "secret".into(),
        };
        account.save(&harness.db).await.unwrap();

        let response = login(&harness, SECRET, json!({ "account_id": account.id })).await;
        let v0::ResponseLogin::MFA { ticket, .. } = response.into_json().await.unwrap() else {
            panic!("logged in without the second step");
        };
        let ticket: MFATicket = harness.db.fetch_ticket_by_token(&ticket).await.unwrap();
        assert!(!ticket.authorised);
    }

    #[rocket::async_test]
    async fn needs_the_secret() {
        let harness = TestHarness::new().await;
        let (account, _, _) = harness.new_user().await;
        let response = login(&harness, "wrong", json!({ "account_id": account.id })).await;
        assert_eq!(response.status(), Status::Unauthorized);
    }
}
