use crate::{rocket, util::test::TestHarness};
use murphy_database::{Bot, File, Metadata, PartialBot, PartialUser, Session};
use murphy_models::v0::{BotCategory, BotListResponse, BotListing, BotListingStatus};
use rocket::http::Status;

#[rocket::async_test]
async fn public_list() {
    let harness = TestHarness::new().await;
    let (_, session, mut owner) = harness.new_user().await;
    let (_, stranger, _) = harness.new_user().await;
    let (mut bot, mut bot_user) = Bot::create(&harness.db, TestHarness::rand_string(), &owner, None)
        .await
        .unwrap();
    let word = TestHarness::rand_string().to_lowercase();

    let listing = BotListing {
        category: BotCategory::Music,
        description: "Plays music on your server, day and night".to_string(),
        languages: vec!["pl".to_string(), "en".to_string()],
        tags: vec![format!("#{}", &word[..10])],
    };
    let path = format!("/bots/{}/discover", bot.id);
    let add = |session: Session, listing: BotListing| {
        let request = harness.client.put(path.clone()).json(&listing);
        TestHarness::with_session(session, request)
    };
    let find = |filter: &str| {
        let request = harness
            .client
            .get(format!("/discover/bots?query={}{filter}", &word[..10]));
        async move {
            request
                .dispatch()
                .await
                .into_json::<BotListResponse>()
                .await
                .unwrap()
                .total
        }
    };

    assert_eq!(
        add(stranger.clone(), listing.clone()).await.status(),
        Status::Forbidden
    );
    // nobody uses it yet
    assert_eq!(
        add(session.clone(), listing.clone()).await.status(),
        Status::BadRequest
    );
    let status: BotListingStatus =
        TestHarness::with_session(session.clone(), harness.client.get(path.clone()))
            .await
            .into_json()
            .await
            .unwrap();
    assert!(!status.qualifies && !status.listed && !status.public);
    assert_eq!((status.servers, status.servers_needed), (0, 5));

    // bots of our own team aren't checked by anybody else
    let badge = PartialUser {
        badges: Some(1),
        ..Default::default()
    };
    owner.update(&harness.db, badge, vec![]).await.unwrap();
    let public = |public: bool| PartialBot {
        public: Some(public),
        ..Default::default()
    };
    bot.update(&harness.db, public(true), vec![]).await.unwrap();
    let avatar = PartialUser {
        avatar: Some(File {
            id: "avatar".to_string(),
            tag: "avatars".to_string(),
            filename: "avatar.png".to_string(),
            hash: None,
            uploaded_at: None,
            uploader_id: None,
            used_for: None,
            deleted: None,
            reported: None,
            metadata: Metadata::File,
            content_type: "image/png".to_string(),
            size: 1,
            message_id: None,
            user_id: None,
            server_id: None,
            object_id: None,
        }),
        ..Default::default()
    };
    bot_user.update(&harness.db, avatar, vec![]).await.unwrap();

    let short = BotListing {
        description: "Music".to_string(),
        ..listing.clone()
    };
    assert_eq!(
        add(session.clone(), short).await.status(),
        Status::BadRequest
    );
    assert_eq!(
        add(session.clone(), listing.clone()).await.status(),
        Status::Ok
    );
    assert_eq!(find("&category=Music&language=pl").await, 1);
    assert_eq!(find("&newest=true").await, 1);
    assert_eq!(find("&category=Games").await, 0);
    assert_eq!(find("&language=de").await, 0);

    // gone while nobody may invite it
    bot.update(&harness.db, public(false), vec![])
        .await
        .unwrap();
    assert_eq!(find("").await, 0);
    bot.update(&harness.db, public(true), vec![]).await.unwrap();

    let remove =
        |session: Session| TestHarness::with_session(session, harness.client.delete(path.clone()));
    assert_eq!(remove(stranger).await.status(), Status::Forbidden);
    assert_eq!(remove(session).await.status(), Status::NoContent);
    assert_eq!(find("").await, 0);
}
