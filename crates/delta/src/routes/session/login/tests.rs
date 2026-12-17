use crate::{rocket, util::test::TestHarness};
use iso8601_timestamp::Timestamp;
use murphy_database::{
    events::client::EventV1, Account, EmailVerification, Lockout, MFATicket, Totp,
};
use murphy_models::v0;
use murphy_result::{Error, ErrorType};
use crate::util::test::PubSubTestHelper;
use rocket::http::{ContentType, Status};

#[rocket::async_test]
async fn success() {
    let harness = TestHarness::new().await;

    let account = Account::new(
        &harness.db,
        "example@validemail.com".into(),
        "password_insecure".into(),
        false,
    )
    .await
    .unwrap();

    let mut pubsub = PubSubTestHelper::new("global").await;

    let res = harness
        .client
        .post("/auth/session/login")
        .header(ContentType::JSON)
        .body(
            json!({
                "email": "EXAMPLE@validemail.com",
                "password": "password_insecure"
            })
            .to_string(),
        )
        .dispatch()
        .await;

    assert_eq!(res.status(), Status::Ok);
    assert!(res.into_json::<v0::Session>().await.is_some());

    let event = pubsub.wait_for_event(|event| match event {
        EventV1::CreateSession { session } => session.user_id == account.id,
        _ => false,
    }).await;
    if !matches!(event, EventV1::CreateSession { .. }) {
        panic!("Received incorrect event type. {:?}", event);
    }
}

#[rocket::async_test]
async fn success_totp_mfa() {
    let harness = TestHarness::new().await;
    let (mut account, _, _) = harness.new_user().await;

    let totp = Totp::Enabled {
        secret: "secret".to_string(),
    };

    account.mfa.totp_token = totp.clone();
    account.save(&harness.db).await.unwrap();

    let res = harness
        .client
        .post("/auth/session/login")
        .header(ContentType::JSON)
        .body(
            json!({
                "email": &account.email,
                "password": "password_insecure"
            })
            .to_string(),
        )
        .dispatch()
        .await;

    assert_eq!(res.status(), Status::Ok);
    let response = serde_json::from_str::<v0::ResponseLogin>(&res.into_string().await.unwrap())
        .expect("`ResponseLogin`");

    if let v0::ResponseLogin::MFA {
        ticket,
        allowed_methods,
    } = response
    {
        assert!(allowed_methods.contains(&v0::MFAMethod::Totp));

        let res = harness
            .client
            .post("/auth/session/login")
            .header(ContentType::JSON)
            .body(
                json!({
                    "mfa_ticket": ticket,
                    "mfa_response": {
                        "totp_code": totp.generate_code().expect("totp code")
                    }
                })
                .to_string(),
            )
            .dispatch()
            .await;

        assert_eq!(res.status(), Status::Ok);
        assert!(serde_json::from_str::<v0::Session>(&res.into_string().await.unwrap()).is_ok());
    } else {
        panic!("expected `ResponseLogin::MFA`")
    }
}

#[rocket::async_test]
async fn success_totp_stored_mfa() {
    let harness = TestHarness::new().await;
    let (mut account, _, _) = harness.new_user().await;

    let totp = Totp::Enabled {
        secret: "secret".to_string(),
    };

    account.mfa.totp_token = totp.clone();
    account.save(&harness.db).await.unwrap();

    let mut ticket = MFATicket::new(account.id.to_string(), true);
    ticket.last_totp_code = Some("token from earlier".into());
    ticket.save(&harness.db).await.unwrap();

    let res = harness
        .client
        .post("/auth/session/login")
        .header(ContentType::JSON)
        .body(
            json!({
                "mfa_ticket": ticket.token,
                "mfa_response": {
                    "totp_code": "token from earlier"
                }
            })
            .to_string(),
        )
        .dispatch()
        .await;

    assert_eq!(res.status(), Status::Ok);
    assert!(serde_json::from_str::<v0::Session>(&res.into_string().await.unwrap()).is_ok());
}

#[rocket::async_test]
async fn fail_totp_invalid_mfa() {
    let harness = TestHarness::new().await;
    let (mut account, _, _) = harness.new_user().await;

    let totp = Totp::Enabled {
        secret: "secret".to_string(),
    };

    account.mfa.totp_token = totp.clone();
    account.save(&harness.db).await.unwrap();

    let res = harness
        .client
        .post("/auth/session/login")
        .json(&json!({
            "email": account.email.clone(),
            "password": "password_insecure"
        }))
        .dispatch()
        .await;

    assert_eq!(res.status(), Status::Ok);
    let response = serde_json::from_str::<v0::ResponseLogin>(&res.into_string().await.unwrap())
        .expect("`ResponseLogin`");

    if let v0::ResponseLogin::MFA {
        ticket,
        allowed_methods,
    } = response
    {
        assert!(allowed_methods.contains(&v0::MFAMethod::Totp));

        let res = harness
            .client
            .post("/auth/session/login")
            .json(&json!({
                "mfa_ticket": ticket,
                "mfa_response": {
                    "totp_code": "some random data"
                }
            }))
            .dispatch()
            .await;

        assert_eq!(res.status(), Status::Unauthorized);
        assert!(matches!(
            res.into_json::<Error>().await.unwrap().error_type,
            ErrorType::InvalidToken,
        ));
    } else {
        panic!("expected `ResponseLogin::MFA`")
    }
}

#[rocket::async_test]
async fn fail_invalid_user() {
    let harness = TestHarness::new().await;

    let res = harness
        .client
        .post("/auth/session/login")
        .json(&json!({
            "email": "example@validemail.com",
            "password": "password_insecure"
        }))
        .dispatch()
        .await;

    assert_eq!(res.status(), Status::Unauthorized);
    assert!(matches!(
        res.into_json::<Error>().await.unwrap().error_type,
        ErrorType::InvalidCredentials,
    ));
}

#[rocket::async_test]
async fn fail_disabled_account() {
    let harness = TestHarness::new().await;

    let mut account = Account::new(
        &harness.db,
        "example@validemail.com".into(),
        "password_insecure".into(),
        false,
    )
    .await
    .unwrap();

    account.disabled = true;
    account.save(&harness.db).await.unwrap();

    let res = harness
        .client
        .post("/auth/session/login")
        .header(ContentType::JSON)
        .body(
            json!({
                "email": "example@validemail.com",
                "password": "password_insecure"
            })
            .to_string(),
        )
        .dispatch()
        .await;

    assert_eq!(res.status(), Status::Ok);
    let response = serde_json::from_str::<v0::ResponseLogin>(&res.into_string().await.unwrap())
        .expect("`ResponseLogin`");

    assert!(matches!(response, v0::ResponseLogin::Disabled { .. }));
}

#[rocket::async_test]
async fn fail_unverified_account() {
    let harness = TestHarness::new().await;

    let mut account = Account::new(
        &harness.db,
        "example@validemail.com".into(),
        "password_insecure".into(),
        false,
    )
    .await
    .unwrap();

    account.verification = EmailVerification::Pending {
        token: "".to_string(),
        expiry: Timestamp::now_utc(),
    };

    account.save(&harness.db).await.unwrap();

    let res = harness
        .client
        .post("/auth/session/login")
        .header(ContentType::JSON)
        .body(
            json!({
                "email": "example@validemail.com",
                "password": "password_insecure"
            })
            .to_string(),
        )
        .dispatch()
        .await;

    assert_eq!(res.status(), Status::Forbidden);
    assert!(matches!(
        res.into_json::<Error>().await.unwrap().error_type,
        ErrorType::UnverifiedAccount,
    ));
}

#[rocket::async_test]
async fn fail_locked_account() {
    let harness = TestHarness::new().await;

    let mut account = Account::new(
        &harness.db,
        "example@validemail.com".into(),
        "password_insecure".into(),
        false,
    )
    .await
    .unwrap();

    account.save(&harness.db).await.unwrap();

    // Attempt 1
    let res = harness
        .client
        .post("/auth/session/login")
        .header(ContentType::JSON)
        .body(
            json!({
                "email": "example@validemail.com",
                "password": "wrong_password"
            })
            .to_string(),
        )
        .dispatch()
        .await;

    assert_eq!(res.status(), Status::Unauthorized);
    assert!(matches!(
        res.into_json::<Error>().await.unwrap().error_type,
        ErrorType::InvalidCredentials,
    ));

    // Attempt 2
    let res = harness
        .client
        .post("/auth/session/login")
        .header(ContentType::JSON)
        .body(
            json!({
                "email": "example@validemail.com",
                "password": "wrong_password"
            })
            .to_string(),
        )
        .dispatch()
        .await;

    assert_eq!(res.status(), Status::Unauthorized);
    assert!(matches!(
        res.into_json::<Error>().await.unwrap().error_type,
        ErrorType::InvalidCredentials,
    ));

    // Attempt 3
    let res = harness
        .client
        .post("/auth/session/login")
        .header(ContentType::JSON)
        .body(
            json!({
                "email": "example@validemail.com",
                "password": "wrong_password"
            })
            .to_string(),
        )
        .dispatch()
        .await;

    assert_eq!(res.status(), Status::Unauthorized);
    assert!(matches!(
        res.into_json::<Error>().await.unwrap().error_type,
        ErrorType::InvalidCredentials,
    ));

    // Attempt 4: Locked Out
    let res = harness
        .client
        .post("/auth/session/login")
        .header(ContentType::JSON)
        .body(
            json!({
                "email": "example@validemail.com",
                "password": "password_insecure"
            })
            .to_string(),
        )
        .dispatch()
        .await;

    assert_eq!(res.status(), Status::Forbidden);
    assert!(matches!(
        res.into_json::<Error>().await.unwrap().error_type,
        ErrorType::LockedOut,
    ));
    // Pretend it expired
    account.lockout = Some(Lockout {
        attempts: 9001,
        expiry: Some(Timestamp::now_utc()),
    });

    account.save(&harness.db).await.unwrap();

    // Once it expires, we can log in.
    let res = harness
        .client
        .post("/auth/session/login")
        .header(ContentType::JSON)
        .body(
            json!({
                "email": "example@validemail.com",
                "password": "password_insecure"
            })
            .to_string(),
        )
        .dispatch()
        .await;

    assert_eq!(res.status(), Status::Ok);
    assert!(serde_json::from_str::<v0::Session>(&res.into_string().await.unwrap()).is_ok());
}
