use crate::{
    rocket,
    util::{
        planned::{now, run},
        test::TestHarness,
    },
};
use murphy_database::{Member, MessageFilter, MessageQuery, MessageTimePeriod};
use rocket::http::{ContentType, Header, Method, Status};
use serde_json::{json, Value};

async fn request(
    harness: &TestHarness,
    method: Method,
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
async fn people_are_reminded_once() {
    let harness = TestHarness::new().await;
    let (_, owner_session, owner) = harness.new_user().await;
    let (_, session, member) = harness.new_user().await;
    let (server, _) = harness.new_server(&owner).await;
    Member::create(&harness.db, &server, &member, None)
        .await
        .expect("`Member`");

    let path = format!("/servers/{}/events", server.id);
    let event = json!({ "name": "Game night", "starts_at": now() + 5 * 60_000 });
    let (status, _) = request(
        &harness,
        Method::Post,
        path.clone(),
        &session.token,
        event.clone(),
    )
    .await;
    assert_eq!(status, Status::Forbidden);

    let (status, created) =
        request(&harness, Method::Post, path.clone(), &owner_session.token, event).await;
    assert_eq!(status, Status::Ok);
    let id = created["_id"].as_str().expect("id").to_string();

    let (status, joined) = request(
        &harness,
        Method::Put,
        format!("{path}/{id}/interest"),
        &session.token,
        json!({}),
    )
    .await;
    assert_eq!(status, Status::Ok);
    assert_eq!(joined["going"], true);
    assert_eq!(joined["interested"], 2);

    run(&harness.db, &harness.amqp).await.unwrap();
    run(&harness.db, &harness.amqp).await.unwrap();
    let channels = harness.db.find_direct_messages(&member.id).await.unwrap();
    assert_eq!(channels.len(), 1);
    let messages = harness
        .db
        .fetch_messages(MessageQuery {
            limit: None,
            filter: MessageFilter {
                channel: Some(channels[0].id().to_string()),
                ..Default::default()
            },
            time_period: MessageTimePeriod::Absolute {
                before: None,
                after: None,
                sort: None,
            },
        })
        .await
        .unwrap();
    assert_eq!(messages.len(), 1);
}

#[rocket::async_test]
async fn messages_are_sent_later() {
    let harness = TestHarness::new().await;
    let (_, session, owner) = harness.new_user().await;
    let (_, other_session, _) = harness.new_user().await;
    let (_, channels) = harness.new_server(&owner).await;
    let path = format!("/channels/{}/schedule", channels[0].id());

    let data = json!({ "content": "Good morning", "at": now() + 1_000 });
    let (status, _) = request(
        &harness,
        Method::Post,
        path.clone(),
        &other_session.token,
        data.clone(),
    )
    .await;
    assert_ne!(status, Status::Ok);
    let (status, _) = request(&harness, Method::Post, path.clone(), &session.token, data).await;
    assert_eq!(status, Status::Ok);
    let (status, _) = request(
        &harness,
        Method::Post,
        path,
        &session.token,
        json!({ "content": "Too late", "at": now() - 1_000 }),
    )
    .await;
    assert_ne!(status, Status::Ok);

    let waiting = || {
        request(
            &harness,
            Method::Get,
            "/users/@me/scheduled".to_string(),
            &session.token,
            json!({}),
        )
    };
    let (_, list) = waiting().await;
    assert_eq!(list[0]["content"], "Good morning");

    tokio::time::sleep(std::time::Duration::from_millis(1_100)).await;
    run(&harness.db, &harness.amqp).await.unwrap();
    assert_eq!(waiting().await.1, json!([]));
    let last = harness
        .db
        .fetch_last_message(channels[0].id())
        .await
        .unwrap()
        .expect("message");
    let message = harness.db.fetch_message(&last).await.unwrap();
    assert_eq!(message.content.as_deref(), Some("Good morning"));
    assert_eq!(message.author, owner.id);
}
