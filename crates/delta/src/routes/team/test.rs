use crate::{rocket, util::test::TestHarness};
use murphy_database::{
    Account, Bot, DiscordLink, MFATicket, PartialBot, PartialUser, Session, Totp, User,
};
use murphy_models::v0::{
    BotCategory, BotListing, TeamAccess, TeamBot, TeamLogResponse, TeamPerson, TeamPersonDetails,
};
use rocket::http::{Header, Status};
use rocket::local::asynchronous::{LocalRequest, LocalResponse};

const FOUNDER: i32 = 16;

async fn badge(harness: &TestHarness, user: &mut User, badges: i32) {
    let partial = PartialUser {
        badges: Some(badges),
        ..Default::default()
    };
    user.update(&harness.db, partial, vec![]).await.unwrap();
}

async fn two_step(harness: &TestHarness, account: &mut Account) {
    account.mfa.totp_token = Totp::Enabled {
        secret: "secret".to_string(),
    };
    account.save(&harness.db).await.unwrap();
}

/// Ask as somebody who has just confirmed it with two-step verification
async fn confirmed<'a>(
    harness: &TestHarness,
    session: &Session,
    request: LocalRequest<'a>,
) -> LocalResponse<'a> {
    let ticket = MFATicket::new(session.user_id.clone(), true);
    ticket.save(&harness.db).await.unwrap();
    let request = request.header(Header::new("X-MFA-Ticket", ticket.token));
    TestHarness::with_session(session.clone(), request).await
}

#[rocket::async_test]
async fn only_the_team_gets_in() {
    let harness = TestHarness::new().await;
    let (_, founder, mut owner) = harness.new_user().await;
    let (mut account, helper, user) = harness.new_user().await;
    let (_, stranger, other) = harness.new_user().await;
    badge(&harness, &mut owner, FOUNDER).await;

    let client = &harness.client;
    let get = |session: &Session, path: &str| {
        TestHarness::with_session(session.clone(), client.get(path.to_string()))
    };
    let access = |session: &Session| {
        let response = get(session, "/team/me");
        async move { response.await.into_json::<TeamAccess>().await.unwrap() }
    };
    let grant = |session: &Session, id: &str, permissions: u32| {
        TestHarness::with_session(
            session.clone(),
            client
                .put(format!("/team/members/{id}"))
                .json(&json!({ "permissions": permissions })),
        )
    };

    // the panel doesn't exist for anybody else
    for path in ["stats", "members", "bots", "log", "reports", "people?query=a"] {
        let path = format!("/team/{path}");
        assert_eq!(client.get(path.clone()).dispatch().await.status(), Status::Unauthorized);
        assert_eq!(get(&stranger, &path).await.status(), Status::NotFound, "{path}");
        assert_eq!(get(&founder, &path).await.status(), Status::Ok, "{path}");
    }

    // without a name there is a list of everybody, one page after another
    let first = get(&founder, "/team/people").await.into_json::<super::Page<TeamPerson>>().await.unwrap();
    let last = first.items.last().unwrap().id.clone();
    assert!(first.total >= 3 && first.items.len() as u64 == first.total.min(25));
    assert!(first.items.windows(2).all(|two| two[0].id > two[1].id));
    assert!(first.items.iter().all(|person| !person.bot));
    let second = get(&founder, "/team/people?page=2").await.into_json::<super::Page<TeamPerson>>().await.unwrap();
    assert!(second.items.iter().all(|person| person.id < last));
    for path in ["servers", "servers?page=2", "bots/all", "bots/all?query=x&page=3", "people?page=0"] {
        assert_eq!(get(&founder, &format!("/team/{path}")).await.status(), Status::Ok, "{path}");
    }

    assert!(!access(&stranger).await.member);
    assert!(access(&founder).await.owner);
    assert_eq!(grant(&stranger, &other.id, 127).await.status(), Status::NotFound);

    // a helper may look at bots, but only after turning on two-step verification
    assert_eq!(grant(&founder, &user.id, 1).await.status(), Status::Ok);
    assert!(access(&helper).await.needs_two_step);
    assert_eq!(get(&helper, "/team/bots").await.status(), Status::Forbidden);
    two_step(&harness, &mut account).await;
    assert!(!access(&helper).await.needs_two_step);
    assert_eq!(get(&helper, "/team/bots").await.status(), Status::Ok);
    for path in ["members", "log", "reports", "people?query=a", "servers?query=a"] {
        let status = get(&helper, &format!("/team/{path}")).await.status();
        assert_eq!(status, Status::Forbidden, "{path}");
    }

    // and can't let others in or give themselves more
    assert_eq!(grant(&helper, &other.id, 127).await.status(), Status::Forbidden);
    assert_eq!(grant(&helper, &user.id, 127).await.status(), Status::Forbidden);

    let removed = TestHarness::with_session(
        founder.clone(),
        client.delete(format!("/team/members/{}", user.id)),
    )
    .await;
    assert_eq!(removed.status(), Status::NoContent);
    assert_eq!(get(&helper, "/team/bots").await.status(), Status::NotFound);

    // everything was written down
    let log: TeamLogResponse = get(&founder, "/team/log").await.into_json().await.unwrap();
    let about: Vec<_> = log
        .entries
        .iter()
        .filter(|entry| entry.target.as_ref() == Some(&user.id))
        .map(|entry| entry.action.as_str())
        .collect();
    assert_eq!(about, ["team_remove", "team_save"]);
}

#[rocket::async_test]
async fn let_in_by_discord() {
    let harness = TestHarness::new().await;
    let (_, founder, mut owner) = harness.new_user().await;
    let (_, _, friend) = harness.new_user().await;
    badge(&harness, &mut owner, FOUNDER).await;

    let discord = (100_000_000_000_000_000u64 + rand::random::<u32>() as u64).to_string();
    let granted = TestHarness::with_session(
        founder,
        harness
            .client
            .put(format!("/team/members/{discord}"))
            .json(&json!({ "permissions": 3 })),
    )
    .await;
    assert_eq!(granted.status(), Status::Ok);
    assert!(friend.team_rights(&harness.db).await.unwrap().is_none());

    let link = DiscordLink {
        id: discord.clone(),
        user: friend.id.clone(),
    };
    harness.db.set_discord_link(&link).await.unwrap();
    let rights = friend.team_rights(&harness.db).await.unwrap().unwrap();
    assert!(!rights.owner && rights.permissions == 3);

    // from now on it belongs to this account, whoever uses that Discord later
    harness.db.delete_discord_links(&friend.id).await.unwrap();
    assert!(friend.team_rights(&harness.db).await.unwrap().is_some());
    let pending = format!("discord:{discord}");
    assert!(harness.db.fetch_team_member(&pending).await.unwrap().is_none());
}

#[rocket::async_test]
async fn people_and_badges() {
    let harness = TestHarness::new().await;
    let (mut account, founder, mut owner) = harness.new_user().await;
    let (mut helper_account, helper, helper_user) = harness.new_user().await;
    let (_, victim, user) = harness.new_user().await;
    badge(&harness, &mut owner, FOUNDER).await;
    two_step(&harness, &mut account).await;
    two_step(&harness, &mut helper_account).await;

    let client = &harness.client;
    // without confirming it, an open session isn't enough
    let grant = || {
        client
            .put(format!("/team/members/{}", helper_user.id))
            .json(&json!({ "permissions": 14 }))
    };
    let plain = TestHarness::with_session(founder.clone(), grant()).await;
    assert_eq!(plain.status(), Status::Unauthorized);
    assert_eq!(confirmed(&harness, &founder, grant()).await.status(), Status::Ok);

    let badges = |id: &str, badges: u32| {
        client
            .put(format!("/team/people/{id}/badges"))
            .json(&json!({ "badges": badges }))
    };
    // helpers give ordinary badges, but nobody makes themselves a founder
    let given = confirmed(&harness, &helper, badges(&user.id, 2)).await;
    assert_eq!(given.into_json::<TeamPerson>().await.unwrap().given_badges, 2);
    for (id, bits) in [(&user.id, 16), (&user.id, 34), (&helper_user.id, 16)] {
        let status = confirmed(&harness, &helper, badges(id, bits)).await.status();
        assert_eq!(status, Status::Forbidden);
    }
    let own = confirmed(&harness, &founder, badges(&owner.id, 0)).await;
    assert_eq!(own.status(), Status::BadRequest);

    let premium = |days: u32| {
        client
            .put(format!("/team/people/{}/premium", user.id))
            .json(&json!({ "days": days }))
    };
    let person: TeamPerson = confirmed(&harness, &helper, premium(30))
        .await
        .into_json()
        .await
        .unwrap();
    assert!(person.premium_until.is_some());

    let suspend = |id: &str| {
        client
            .put(format!("/team/people/{id}/suspension"))
            .json(&json!({ "days": 3, "reason": "Spam" }))
    };
    for id in [&owner.id, &helper_user.id] {
        let status = confirmed(&harness, &helper, suspend(id)).await.status();
        assert_eq!(status, Status::BadRequest, "{id}");
    }
    let done = confirmed(&harness, &helper, suspend(&user.id)).await;
    assert_eq!(done.status(), Status::Ok);
    let out = TestHarness::with_session(victim, client.get("/users/@me")).await;
    assert_eq!(out.status(), Status::Unauthorized);

    let details: TeamPersonDetails = TestHarness::with_session(
        helper.clone(),
        client.get(format!("/team/people/{}", user.id)),
    )
    .await
    .into_json()
    .await
    .unwrap();
    assert!(details.person.suspended_until.is_some());
    assert_eq!(details.log.len(), 3);

    let back = TestHarness::with_session(
        helper,
        client.delete(format!("/team/people/{}/suspension", user.id)),
    )
    .await;
    assert_eq!(back.status(), Status::NoContent);
    let user = harness.db.fetch_user(&user.id).await.unwrap();
    assert!(user.suspended_until.is_none() && user.flags == Some(0));
    assert!(!harness.db.fetch_account(&user.id).await.unwrap().disabled);
}

#[rocket::async_test]
async fn bots_are_checked_first() {
    let harness = TestHarness::new().await;
    let (_, founder, mut owner) = harness.new_user().await;
    let (_, _, maker) = harness.new_user().await;
    badge(&harness, &mut owner, FOUNDER).await;

    let (mut bot, _) = Bot::create(&harness.db, TestHarness::rand_string(), &maker, None)
        .await
        .unwrap();
    let request = PartialBot {
        public: Some(true),
        listing_request: Some(BotListing {
            category: BotCategory::Fun,
            description: "Tells a joke whenever somebody asks for it".to_string(),
            languages: vec!["en".to_string()],
            tags: vec![],
        }),
        ..Default::default()
    };
    bot.update(&harness.db, request.clone(), vec![]).await.unwrap();

    let client = &harness.client;
    let decide = |body: serde_json::Value| {
        TestHarness::with_session(
            founder.clone(),
            client.post(format!("/team/bots/{}", bot.id)).json(&body),
        )
    };
    let waiting: Vec<TeamBot> =
        TestHarness::with_session(founder.clone(), client.get("/team/bots"))
            .await
            .into_json()
            .await
            .unwrap();
    assert!(waiting.iter().any(|one| one.person.id == bot.id));

    // people have to hear why
    let silent = decide(json!({ "decision": "Reject" })).await;
    assert_eq!(silent.status(), Status::BadRequest);
    let rejected = decide(json!({ "decision": "Reject", "reason": "It is offline" })).await;
    assert_eq!(rejected.status(), Status::NoContent);
    let stored = harness.db.fetch_bot(&bot.id).await.unwrap();
    assert!(stored.listing_request.is_none() && !stored.verified);
    assert_eq!(stored.listing_answer.as_deref(), Some("It is offline"));

    let mut stored = stored;
    stored.update(&harness.db, request, vec![]).await.unwrap();
    let approved = decide(json!({ "decision": "Approve" })).await;
    assert_eq!(approved.status(), Status::NoContent);
    let stored = harness.db.fetch_bot(&bot.id).await.unwrap();
    assert!(stored.verified && stored.discoverable && stored.listing.is_some());
    assert!(stored.listing_request.is_none());

    let revoked = decide(json!({ "decision": "Revoke", "reason": "Spam" })).await;
    assert_eq!(revoked.status(), Status::NoContent);
    assert!(!harness.db.fetch_bot(&bot.id).await.unwrap().verified);
    let gone = decide(json!({ "decision": "ShutDown", "reason": "Raids" })).await;
    assert_eq!(gone.status(), Status::NoContent);
    assert!(harness.db.fetch_bot(&bot.id).await.is_err());
}
