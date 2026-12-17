use crate::{rocket, util::test::TestHarness};
use iso8601_timestamp::{Duration, Timestamp};
use murphy_database::{PartialServer, Server};
use murphy_models::v0::{DataSetServerAddress, InviteResponse};
use rocket::http::Status;

async fn set(harness: &TestHarness, session: &murphy_database::Session, server: &Server, address: &str) -> Status {
    TestHarness::with_session(
        session.clone(),
        harness
            .client
            .put(format!("/servers/{}/address", server.id))
            .json(&DataSetServerAddress {
                address: address.to_string(),
            }),
    )
    .await
    .status()
}

async fn premium(harness: &TestHarness, server: &Server, hours: i64) {
    harness
        .db
        .update_server(
            &server.id,
            &PartialServer {
                premium_until: Some(Timestamp::now_utc() + Duration::hours(hours)),
                ..Default::default()
            },
            vec![],
        )
        .await
        .unwrap();
}

#[rocket::async_test]
async fn custom_address() {
    let harness = TestHarness::new().await;
    let (_, session, owner) = harness.new_user().await;
    let (_, stranger, _) = harness.new_user().await;
    let (server, _) = harness.new_server(&owner).await;
    let (other, _) = harness.new_server(&owner).await;
    let address = format!("klub-{}", TestHarness::rand_string().to_lowercase());

    // only with Premium, and only for people who run the server
    assert_eq!(set(&harness, &session, &server, &address).await, Status::Forbidden);
    premium(&harness, &server, 1).await;
    premium(&harness, &other, 1).await;
    assert_eq!(set(&harness, &stranger, &server, &address).await, Status::Forbidden);

    for bad in ["ab", "Zażółć", "a b c", "-abc", "a--b", "murphy-hq", "m-u-r-p-h-y", "support", "login", "a/b"] {
        assert_eq!(set(&harness, &session, &server, bad).await, Status::BadRequest, "{bad}");
    }

    assert_eq!(set(&harness, &session, &server, &address.to_uppercase()).await, Status::Ok);
    assert_eq!(set(&harness, &session, &server, &address).await, Status::Ok);
    assert_eq!(set(&harness, &session, &other, &address).await, Status::Conflict);

    let invite = || harness.client.get(format!("/invites/{address}")).dispatch();
    match invite().await.into_json::<InviteResponse>().await.unwrap() {
        InviteResponse::Server { code, server_id, .. } => {
            assert_eq!(code, address);
            assert_eq!(server_id, server.id);
        }
        _ => unreachable!(),
    }

    // it rests while there is no Premium, but nobody else can take it
    premium(&harness, &server, -1).await;
    assert_eq!(invite().await.status(), Status::NotFound);
    assert_eq!(set(&harness, &session, &other, &address).await, Status::Conflict);
    premium(&harness, &server, 1).await;

    let joined = TestHarness::with_session(
        stranger,
        harness.client.post(format!("/invites/{address}")),
    )
    .await;
    assert_eq!(joined.status(), Status::Ok);

    let removed = TestHarness::with_session(
        session.clone(),
        harness.client.delete(format!("/servers/{}/address", server.id)),
    )
    .await;
    assert_eq!(removed.status(), Status::NoContent);
    assert_eq!(invite().await.status(), Status::NotFound);
    assert_eq!(set(&harness, &session, &other, &address).await, Status::Ok);
}
