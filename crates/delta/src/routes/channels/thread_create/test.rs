use crate::{rocket, util::test::TestHarness};
use murphy_database::{Channel, Member};
use murphy_models::v0;
use rocket::http::{ContentType, Header, Status};
use serde_json::{json, Value};

async fn request(
    harness: &TestHarness,
    method: rocket::http::Method,
    path: String,
    token: &str,
    body: Value,
) -> (Status, Value) {
    let response = harness
        .client
        .req(method, path)
        .header(ContentType::JSON)
        .header(Header::new("X-Session-Token", token.to_string()))
        .body(body.to_string())
        .dispatch()
        .await;
    let status = response.status();
    let text = response.into_string().await.unwrap_or_default();
    (status, serde_json::from_str(&text).unwrap_or_default())
}

#[rocket::async_test]
async fn threads_follow_their_channel() {
    use rocket::http::Method::{Delete, Patch, Post};

    let harness = TestHarness::new().await;
    let (_, owner_session, owner) = harness.new_user().await;
    let (_, session, member) = harness.new_user().await;
    let (server, channels) = harness.new_server(&owner).await;
    Member::create(&harness.db, &server, &member, None)
        .await
        .expect("`Member`");
    let channel = channels[0].id().to_string();

    let (status, thread) = request(
        &harness,
        Post,
        format!("/channels/{channel}/threads"),
        &session.token,
        json!({ "name": "About the map" }),
    )
    .await;
    assert_eq!(status, Status::Ok);
    let id = thread["_id"].as_str().expect("id").to_string();
    assert_eq!(thread["thread"]["channel"], channel);
    assert_eq!(thread["thread"]["author"], member.id);

    // listed in the server, and the channel isn't replaced
    let known = harness.db.fetch_server(&server.id).await.unwrap().channels;
    assert!(known.contains(&id) && known.contains(&channel));

    // none inside of another
    let (status, _) = request(
        &harness,
        Post,
        format!("/channels/{id}/threads"),
        &session.token,
        json!({ "name": "Deeper" }),
    )
    .await;
    assert_ne!(status, Status::Ok);

    // whoever started it can rename and close it, but nothing else
    let edit = |token: String, data: Value| {
        request(&harness, Patch, format!("/channels/{id}"), Box::leak(token.into_boxed_str()), data)
    };
    let (status, _) = edit(session.token.clone(), json!({ "name": "The new map" })).await;
    assert_eq!(status, Status::Ok);
    let (status, _) = edit(session.token.clone(), json!({ "nsfw": true })).await;
    assert_eq!(status, Status::Forbidden);
    let (status, closed) = edit(session.token.clone(), json!({ "archived": true })).await;
    assert_eq!(status, Status::Ok);
    assert_eq!(closed["thread"]["closed_by"], member.id);

    let write = || {
        request(
            &harness,
            Post,
            format!("/channels/{id}/messages"),
            &session.token,
            json!({ "content": "hello" }),
        )
    };
    assert_eq!(write().await.0, Status::Forbidden);
    edit(session.token.clone(), json!({ "archived": false })).await;
    assert_eq!(write().await.0, Status::Ok);

    // what staff closed stays closed
    edit(owner_session.token.clone(), json!({ "archived": true })).await;
    let (status, _) = edit(session.token.clone(), json!({ "archived": false })).await;
    assert_eq!(status, Status::Forbidden);

    // hidden together with the channel
    let mut parent = harness.db.fetch_channel(&channel).await.unwrap();
    parent
        .update(
            &harness.db,
            murphy_database::PartialChannel {
                default_permissions: Some(murphy_permissions::OverrideField {
                    a: 0,
                    d: murphy_permissions::ChannelPermission::ViewChannel as i64,
                }),
                ..Default::default()
            },
            vec![],
        )
        .await
        .unwrap();
    let (status, _) = request(
        &harness,
        rocket::http::Method::Get,
        format!("/channels/{id}"),
        &session.token,
        json!({}),
    )
    .await;
    assert_eq!(status, Status::Forbidden);

    // and gone together with it
    let (status, _) = request(
        &harness,
        Delete,
        format!("/channels/{channel}"),
        &owner_session.token,
        json!({}),
    )
    .await;
    assert_eq!(status, Status::NoContent);
    assert!(harness.db.fetch_channel(&id).await.is_err());
}

#[rocket::async_test]
async fn forums_only_hold_threads() {
    let harness = TestHarness::new().await;
    let (_, session, owner) = harness.new_user().await;
    let (mut server, _) = harness.new_server(&owner).await;
    let forum = Channel::create_server_channel(
        &harness.db,
        &mut server,
        v0::DataCreateServerChannel {
            name: "help".to_string(),
            forum: Some(true),
            ..Default::default()
        },
        true,
    )
    .await
    .expect("`Channel`");

    let post = |path: String, data: Value| {
        request(
            &harness,
            rocket::http::Method::Post,
            path,
            &session.token,
            data,
        )
    };
    let (status, _) = post(
        format!("/channels/{}/messages", forum.id()),
        json!({ "content": "hello" }),
    )
    .await;
    assert_ne!(status, Status::Ok);

    let (status, thread) = post(
        format!("/channels/{}/threads", forum.id()),
        json!({ "name": "How do I join?" }),
    )
    .await;
    assert_eq!(status, Status::Ok);
    let (status, _) = post(
        format!("/channels/{}/messages", thread["_id"].as_str().unwrap()),
        json!({ "content": "hello" }),
    )
    .await;
    assert_eq!(status, Status::Ok);
}
