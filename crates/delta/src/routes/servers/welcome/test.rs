use murphy_database::{Member, PartialRole, Role, Session};
use murphy_models::v0;
use murphy_permissions::{ChannelPermission, OverrideField};
use rocket::http::{Header, Status};
use serde_json::Value;

use crate::{rocket, util::test::TestHarness};

async fn set(harness: &TestHarness, session: &Session, server: &str, data: Value) -> Status {
    harness
        .client
        .put(format!("/servers/{server}/welcome"))
        .header(Header::new("X-Session-Token", session.token.clone()))
        .json(&data)
        .dispatch()
        .await
        .status()
}

#[rocket::async_test]
async fn members_choose_harmless_roles() {
    let harness = TestHarness::new().await;
    let (_, owner, owner_user) = harness.new_user().await;
    let (_, member, member_user) = harness.new_user().await;
    let (server, channels) = harness.new_server(&owner_user).await;
    Member::create(&harness.db, &server, &member_user, Some(channels))
        .await
        .unwrap();

    let role = |name: &str, allow: u64| {
        let (name, db, server) = (name.to_string(), &harness.db, &server);
        async move {
            let mut role = Role::create(db, server, name).await.unwrap();
            let permissions = OverrideField {
                a: allow as i64,
                d: 0,
            };
            let partial = PartialRole {
                permissions: Some(permissions),
                ..Default::default()
            };
            role.update(db, &server.id, partial, vec![]).await.unwrap();
            role.id
        }
    };
    let games = role("games", 0).await;
    let other = role("other", 0).await;
    let staff = role("staff", ChannelPermission::BanMembers as u64).await;

    let offer = |id: &str| json!({ "text": "Hi", "roles": [{ "id": id, "emoji": "x" }] });
    assert_eq!(
        set(&harness, &member, &server.id, offer(&games)).await,
        Status::Forbidden
    );
    assert_ne!(
        set(&harness, &owner, &server.id, offer(&staff)).await,
        Status::Ok
    );
    assert_eq!(
        set(&harness, &owner, &server.id, offer(&games)).await,
        Status::Ok
    );

    let path = |id: &str| format!("/servers/{}/welcome/roles/{id}", server.id);
    let token = || Header::new("X-Session-Token", member.token.clone());
    for id in [&other, &staff] {
        let response = harness.client.put(path(id)).header(token()).dispatch().await;
        assert_ne!(response.status(), Status::Ok);
    }
    let chosen: v0::Member = harness
        .client
        .put(path(&games))
        .header(token())
        .dispatch()
        .await
        .into_json()
        .await
        .unwrap();
    assert_eq!(chosen.roles, [games.clone()]);
    let left: v0::Member = harness
        .client
        .delete(path(&games))
        .header(token())
        .dispatch()
        .await
        .into_json()
        .await
        .unwrap();
    assert!(left.roles.is_empty());
}
