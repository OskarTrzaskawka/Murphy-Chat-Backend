use crate::{rocket, util::test::TestHarness};
use iso8601_timestamp::{Duration, Timestamp};
use murphy_database::{Member, PartialServer, RemovalIntention, Server, Session};
use murphy_models::v0::{self, DataWearTag, ServerTag};
use rocket::http::Status;

async fn set(harness: &TestHarness, session: &Session, server: &Server, text: &str, icon: &str, colour: &str) -> Status {
    set_open(harness, session, server, text, icon, colour, false).await
}

async fn set_open(harness: &TestHarness, session: &Session, server: &Server, text: &str, icon: &str, colour: &str, open: bool) -> Status {
    TestHarness::with_session(
        session.clone(),
        harness.client.put(format!("/servers/{}/tag", server.id)).json(&ServerTag {
            text: text.to_string(),
            icon: icon.to_string(),
            colour: colour.to_string(),
            open,
        }),
    )
    .await
    .status()
}

async fn wear(harness: &TestHarness, session: &Session, server: &Server) -> Status {
    TestHarness::with_session(
        session.clone(),
        harness.client.put("/users/@me/tag").json(&DataWearTag {
            server: server.id.clone(),
        }),
    )
    .await
    .status()
}

async fn worn(harness: &TestHarness, session: &Session) -> Option<v0::UserTag> {
    TestHarness::with_session(session.clone(), harness.client.get("/users/@me"))
        .await
        .into_json::<v0::User>()
        .await
        .expect("`User`")
        .tag
}

fn random_tag() -> String {
    TestHarness::rand_string()
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(4)
        .collect()
}

async fn premium(harness: &TestHarness, server: &Server, hours: i64) {
    let mut server = harness.db.fetch_server(&server.id).await.unwrap();
    server
        .update(
            &harness.db,
            PartialServer {
                premium_until: Some(Timestamp::now_utc() + Duration::hours(hours)),
                ..Default::default()
            },
            vec![],
        )
        .await
        .unwrap();
    server.refresh_worn_tags(&harness.db).await.unwrap();
}

#[rocket::async_test]
async fn server_tag() {
    let harness = TestHarness::new().await;
    let (_, session, owner) = harness.new_user().await;
    let (_, theirs, person) = harness.new_user().await;
    let (_, stranger, _) = harness.new_user().await;
    let (server, channels) = harness.new_server(&owner).await;
    Member::create(&harness.db, &server, &owner, Some(channels.clone())).await.ok();
    let (member, _) = Member::create(&harness.db, &server, &person, Some(channels)).await.unwrap();

    let tag = random_tag();
    let polish = format!("\u{17b}{}", &random_tag()[1..]);

    // only with Premium, and only for people who run the server
    assert_eq!(set(&harness, &session, &server, "GRY", "sword", "#ff6b5e").await, Status::Forbidden);
    premium(&harness, &server, 1).await;
    assert_eq!(wear(&harness, &theirs, &server).await, Status::NotFound);
    assert_eq!(set(&harness, &theirs, &server, "GRY", "sword", "#ff6b5e").await, Status::Forbidden);

    for (text, icon, colour) in [
        ("A", "sword", "#ff6b5e"),
        ("ABCDE", "sword", "#ff6b5e"),
        ("A B", "sword", "#ff6b5e"),
        ("A\u{202e}B", "sword", "#ff6b5e"),
        ("GRY", "nothing", "#ff6b5e"),
        ("GRY", "sword", "red"),
        ("GRY", "sword", "#ff6b5e;x"),
        ("GRY", "sword", "#zzzzzz"),
    ] {
        assert_eq!(set(&harness, &session, &server, text, icon, colour).await, Status::BadRequest, "{text} {icon} {colour}");
    }

    assert_eq!(set(&harness, &session, &server, &polish, "leaf", "#36E0C8").await, Status::Ok);

    // members wear it, others can't
    assert_ne!(wear(&harness, &stranger, &server).await, Status::Ok);
    assert!(worn(&harness, &stranger).await.is_none());
    assert_eq!(wear(&harness, &theirs, &server).await, Status::Ok);
    let wearing = worn(&harness, &theirs).await.unwrap();
    assert_eq!((wearing.server, wearing.text, wearing.colour), (server.id.clone(), polish, "#36e0c8".to_string()));

    // a new tag reaches everybody who wears the old one
    assert_eq!(set(&harness, &session, &server, &tag, "sword", "#ff6b5e").await, Status::Ok);
    assert_eq!(worn(&harness, &theirs).await.unwrap().text, tag);

    // nobody sees it without Premium, and it comes back with it
    premium(&harness, &server, -1).await;
    assert!(worn(&harness, &theirs).await.is_none());
    premium(&harness, &server, 1).await;
    assert!(worn(&harness, &theirs).await.is_some());

    // it comes off when they leave
    member.remove(&harness.db, &server, RemovalIntention::Leave, true).await.unwrap();
    assert!(worn(&harness, &theirs).await.is_none());

    // and when they take it off, or the server does
    assert_eq!(wear(&harness, &session, &server).await, Status::Ok);
    let status = TestHarness::with_session(
        session.clone(),
        harness.client.patch("/users/@me").json(&json!({ "remove": ["Tag"] })),
    )
    .await
    .status();
    assert_eq!(status, Status::Ok);
    assert!(worn(&harness, &session).await.is_none());

    assert_eq!(wear(&harness, &session, &server).await, Status::Ok);
    let remove = |session: &Session| {
        TestHarness::with_session(session.clone(), harness.client.delete(format!("/servers/{}/tag", server.id)))
    };
    assert_eq!(remove(&stranger).await.status(), Status::Forbidden);
    assert_eq!(remove(&session).await.status(), Status::NoContent);
    assert!(worn(&harness, &session).await.is_none());
}

#[rocket::async_test]
async fn tags_are_unique_and_open_the_door() {
    let harness = TestHarness::new().await;
    let (_, session, owner) = harness.new_user().await;
    let (_, stranger, _) = harness.new_user().await;
    let (server, _) = harness.new_server(&owner).await;
    let (other, _) = harness.new_server(&owner).await;
    premium(&harness, &server, 1).await;
    premium(&harness, &other, 1).await;
    let tag = random_tag();

    let check = |session: &Session, server: &Server, text: String| {
        TestHarness::with_session(session.clone(), harness.client.get(format!("/servers/{}/tag/{text}", server.id)))
    };
    let free = |response: rocket::local::asynchronous::LocalResponse<'_>| response.status() == Status::Ok;
    assert!(free(check(&session, &server, tag.clone()).await));
    assert_eq!(check(&stranger, &server, tag.clone()).await.status(), Status::Forbidden);

    let (check, asking, asked) = (&check, &session, &other);
    let answer = |text: String| async move {
        check(asking, asked, text).await.into_json::<v0::TagAvailability>().await.unwrap()
    };
    assert!(answer(tag.clone()).await.available);
    assert_eq!(set(&harness, &session, &server, &tag, "gem", "#ff6b5e").await, Status::Ok);
    assert!(!answer(tag.to_lowercase()).await.available);
    assert!(!answer("toolong".to_string()).await.valid);
    assert_eq!(set(&harness, &session, &other, &tag.to_uppercase(), "gem", "#ff6b5e").await, Status::Conflict);
    // a server can save its own tag again
    assert_eq!(set(&harness, &session, &server, &tag, "star", "#ff6b5e").await, Status::Ok);

    // the tag is an invite only if the owner wants that
    let join = || TestHarness::with_session(stranger.clone(), harness.client.post(format!("/invites/~{tag}")));
    assert_eq!(join().await.status(), Status::NotFound);
    assert_eq!(set_open(&harness, &session, &server, &tag, "star", "#ff6b5e", true).await, Status::Ok);
    premium(&harness, &server, -1).await;
    assert_eq!(join().await.status(), Status::NotFound);
    premium(&harness, &server, 1).await;
    assert_eq!(join().await.status(), Status::Ok);
    assert_eq!(wear(&harness, &stranger, &server).await, Status::Ok);
}
