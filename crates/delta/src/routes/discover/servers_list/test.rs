use crate::{rocket, util::test::TestHarness};
use murphy_database::{File, Metadata, PartialServer, Server};
use murphy_models::v0::{
    ServerCategory, ServerListResponse, ServerListing, ServerListingStatus,
};
use rocket::http::Status;

#[rocket::async_test]
async fn public_list() {
    let harness = TestHarness::new().await;
    let (_, session, owner) = harness.new_user().await;
    let (_, stranger, _) = harness.new_user().await;
    let (server, _) = harness.new_server(&owner).await;
    let word = TestHarness::rand_string().to_lowercase();

    let listing = ServerListing {
        category: ServerCategory::Gaming,
        language: "pl".to_string(),
        tags: vec![format!("#{}", &word[..10])],
    };
    let path = format!("/servers/{}/discover", server.id);
    let add = |session: murphy_database::Session| {
        TestHarness::with_session(session, harness.client.put(path.clone()).json(&listing))
    };
    let find = |filter: String| {
        let request = harness
            .client
            .get(format!("/discover/servers?query={}{filter}", &word[..10]));
        async move {
            request
                .dispatch()
                .await
                .into_json::<ServerListResponse>()
                .await
                .unwrap()
                .total
        }
    };

    // a new and empty server doesn't qualify
    assert_eq!(add(stranger.clone()).await.status(), Status::Forbidden);
    assert_eq!(add(session.clone()).await.status(), Status::BadRequest);
    let status: ServerListingStatus =
        TestHarness::with_session(session.clone(), harness.client.get(path.clone()))
            .await
            .into_json()
            .await
            .unwrap();
    assert!(!status.qualifies && !status.listed && !status.has_icon);
    assert_eq!(status.members_needed, 25);

    let change = |partial: PartialServer| {
        let (db, id) = (&harness.db, server.id.clone());
        async move { db.update_server(&id, &partial, vec![]).await.unwrap() }
    };
    change(PartialServer {
        flags: Some(1),
        description: Some("A place for everyone who likes games".to_string()),
        icon: Some(File {
            id: "icon".to_string(),
            tag: "icons".to_string(),
            filename: "icon.png".to_string(),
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
    })
    .await;

    assert_eq!(add(session.clone()).await.status(), Status::Ok);
    assert_eq!(find("&category=Gaming&language=pl".to_string()).await, 1);
    assert_eq!(find("&order=New".to_string()).await, 1);
    assert_eq!(find("&category=Music".to_string()).await, 0);
    assert_eq!(find("&skip=1".to_string()).await, 1);

    // strangers can walk in
    let joined = TestHarness::with_session(
        stranger,
        harness.client.post(format!("/invites/{}", server.id)),
    )
    .await;
    assert_eq!(joined.status(), Status::Ok);

    // hidden while something is missing
    change(PartialServer {
        description: Some("short".to_string()),
        ..Default::default()
    })
    .await;
    assert_eq!(find(String::new()).await, 0);

    let removed =
        TestHarness::with_session(session, harness.client.delete(path.clone())).await;
    assert_eq!(removed.status(), Status::NoContent);
    let server: Server = harness.db.fetch_server(&server.id).await.unwrap();
    assert!(!server.discoverable);
}
