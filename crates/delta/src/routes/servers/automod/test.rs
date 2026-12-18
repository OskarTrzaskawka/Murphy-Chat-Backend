use murphy_database::{Member, Session};
use murphy_models::v0;
use rocket::http::{Header, Status};
use serde_json::Value;

use crate::{rocket, util::test::TestHarness};

async fn request(harness: &TestHarness, session: &Session, server: &str, rules: Value) -> Status {
    harness
        .client
        .put(format!("/servers/{server}/automod"))
        .header(Header::new("X-Session-Token", session.token.clone()))
        .json(&rules)
        .dispatch()
        .await
        .status()
}

async fn write(harness: &TestHarness, session: &Session, channel: &str, text: &str) -> Status {
    harness
        .client
        .post(format!("/channels/{channel}/messages"))
        .header(Header::new("X-Session-Token", session.token.clone()))
        .json(&json!({ "content": text }))
        .dispatch()
        .await
        .status()
}

#[rocket::async_test]
async fn rules_apply_to_members_only() {
    let harness = TestHarness::new().await;
    let (_, owner, owner_user) = harness.new_user().await;
    let (_, member, member_user) = harness.new_user().await;
    let (server, channels) = harness.new_server(&owner_user).await;
    Member::create(&harness.db, &server, &member_user, Some(channels))
        .await
        .unwrap();
    let channel = harness.new_channel(&server).await;
    let quiet = harness.new_channel(&server).await;

    let rules = json!({ "words": [" kot "], "exempt_channels": [quiet.id()], "timeout": 5 });
    assert_eq!(
        request(&harness, &member, &server.id, rules.clone()).await,
        Status::Forbidden
    );
    assert_eq!(request(&harness, &owner, &server.id, rules).await, Status::Ok);

    // nobody finds out about the rules from the server itself
    let seen = harness
        .client
        .get(format!("/servers/{}", server.id))
        .header(Header::new("X-Session-Token", member.token.clone()))
        .dispatch()
        .await
        .into_string()
        .await
        .unwrap();
    assert!(!seen.contains("kot"));

    assert_eq!(write(&harness, &owner, channel.id(), "kot").await, Status::Ok);
    assert_eq!(write(&harness, &member, quiet.id(), "kot").await, Status::Ok);
    assert_eq!(write(&harness, &member, channel.id(), "pies").await, Status::Ok);
    assert_eq!(
        write(&harness, &member, channel.id(), "a K0T").await,
        Status::Forbidden
    );

    // timed out, and it is in the log
    assert_eq!(
        write(&harness, &member, channel.id(), "pies").await,
        Status::Forbidden
    );
    let log: v0::AuditLogQueryResponse = harness
        .client
        .get(format!("/servers/{}/audit_logs", server.id))
        .header(Header::new("X-Session-Token", owner.token.clone()))
        .dispatch()
        .await
        .into_json()
        .await
        .unwrap();
    assert!(log.audit_logs.iter().any(|entry| matches!(
        &entry.action,
        v0::AuditLogEntryAction::Automod { rule: v0::AutomodRule::Words, content: Some(text), .. }
            if text == "a K0T"
    )));
}

#[rocket::async_test]
async fn the_same_message_again_is_spam() {
    let harness = TestHarness::new().await;
    let (_, owner, owner_user) = harness.new_user().await;
    let (_, member, member_user) = harness.new_user().await;
    let (server, channels) = harness.new_server(&owner_user).await;
    Member::create(&harness.db, &server, &member_user, Some(channels))
        .await
        .unwrap();
    let channel = harness.new_channel(&server).await;
    assert_eq!(
        request(&harness, &owner, &server.id, json!({ "spam": true })).await,
        Status::Ok
    );

    let mut refused = 0;
    for _ in 0..6 {
        if write(&harness, &member, channel.id(), "buy this").await == Status::Forbidden {
            refused += 1;
        }
    }
    assert!(refused > 0);
}
