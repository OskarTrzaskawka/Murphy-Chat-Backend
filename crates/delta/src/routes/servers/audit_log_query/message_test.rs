use std::time::Duration;

use crate::{rocket, util::test::TestHarness};
use murphy_database::{Channel, Member, PartialChannel, PartialMember, Server, Session};
use murphy_models::v0::{self, AuditLogEntryAction};
use murphy_permissions::{ChannelPermission, OverrideField};
use rocket::http::Status;

async fn send(harness: &TestHarness, session: &Session, channel: &str, text: &str) -> String {
    TestHarness::with_session(
        session.clone(),
        harness.client.post(format!("/channels/{channel}/messages")).json(&json!({ "content": text })),
    )
    .await
    .into_json::<v0::Message>()
    .await
    .expect("`Message`")
    .id
}

async fn log(harness: &TestHarness, session: &Session, server: &Server) -> Vec<AuditLogEntryAction> {
    // entries are written by a task of their own
    tokio::time::sleep(Duration::from_millis(250)).await;
    TestHarness::with_session(
        session.clone(),
        harness.client.get(format!("/servers/{}/audit_logs", server.id)),
    )
    .await
    .into_json::<v0::AuditLogQueryResponse>()
    .await
    .expect("`AuditLogQueryResponse`")
    .audit_logs
    .into_iter()
    .map(|entry| entry.action)
    .collect()
}

#[rocket::async_test]
async fn messages_in_the_log() {
    let harness = TestHarness::new().await;
    let (_, session, owner) = harness.new_user().await;
    let (_, helper_session, helper) = harness.new_user().await;
    let (server, channels) = harness.new_server(&owner).await;
    Member::create(&harness.db, &server, &owner, Some(channels.clone())).await.ok();
    let (mut member, _) = Member::create(&harness.db, &server, &helper, Some(channels)).await.unwrap();
    let mut channel: Channel = harness.new_channel(&server).await;
    let id = channel.id().to_string();

    let role = harness
        .new_role(
            &server,
            1,
            Some(OverrideField {
                a: ChannelPermission::ViewAuditLogs as i64,
                d: 0,
            }),
        )
        .await;

    // without the permission nobody sees any of it
    let status = TestHarness::with_session(
        helper_session.clone(),
        harness.client.get(format!("/servers/{}/audit_logs", server.id)),
    )
    .await
    .status();
    assert_eq!(status, Status::Forbidden);
    member
        .update(
            &harness.db,
            PartialMember {
                roles: Some(vec![role.id]),
                ..Default::default()
            },
            vec![],
        )
        .await
        .unwrap();

    let message = send(&harness, &session, &id, "before").await;
    TestHarness::with_session(
        session.clone(),
        harness.client.patch(format!("/channels/{id}/messages/{message}")).json(&json!({ "content": "after" })),
    )
    .await;
    TestHarness::with_session(session.clone(), harness.client.delete(format!("/channels/{id}/messages/{message}"))).await;

    let many = [send(&harness, &session, &id, "one").await, send(&harness, &session, &id, "two").await];
    let status = TestHarness::with_session(
        session.clone(),
        harness.client.delete(format!("/channels/{id}/messages/bulk")).json(&json!({ "ids": many })),
    )
    .await
    .status();
    assert_eq!(status, Status::NoContent);

    for reader in [&session, &helper_session] {
        let entries = log(&harness, reader, &server).await;
        assert!(entries.iter().any(|entry| matches!(entry, AuditLogEntryAction::MessageEdit { before, after, .. }
            if before.as_deref() == Some("before") && after.as_deref() == Some("after"))));
        assert!(entries.iter().any(|entry| matches!(entry, AuditLogEntryAction::MessageDelete { content, author, .. }
            if content.as_deref() == Some("after") && *author == owner.id)));
        assert!(entries.iter().any(|entry| matches!(entry, AuditLogEntryAction::MessageBulkDelete { messages, count, .. }
            if *count == 2 && messages.iter().map(|m| m.content.as_deref().unwrap()).eq(["one", "two"]))));
    }

    // what was written in a hidden channel stays hidden, also in the log
    channel
        .update(
            &harness.db,
            PartialChannel {
                default_permissions: Some(OverrideField {
                    a: 0,
                    d: ChannelPermission::ViewChannel as i64,
                }),
                ..Default::default()
            },
            vec![],
        )
        .await
        .unwrap();
    let entries = log(&harness, &helper_session, &server).await;
    assert_eq!(entries.len(), 3);
    for entry in entries {
        match entry {
            AuditLogEntryAction::MessageEdit { before, after, .. } => assert!(before.is_none() && after.is_none()),
            AuditLogEntryAction::MessageDelete { content, .. } => assert!(content.is_none()),
            AuditLogEntryAction::MessageBulkDelete { messages, .. } => {
                assert!(messages.iter().all(|message| message.content.is_none()))
            }
            other => panic!("{other:?}"),
        }
    }
    assert!(log(&harness, &session, &server).await.iter().any(|entry| matches!(entry,
        AuditLogEntryAction::MessageDelete { content, .. } if content.is_some())));
}
