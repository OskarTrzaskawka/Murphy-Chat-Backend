use murphy_database::{
    util::{permissions::DatabasePermissionQuery, reference::Reference},
    Channel, Database, User,
};
use murphy_models::v0;
use murphy_permissions::{calculate_user_permissions, UserPermission};
use murphy_result::Result;
use rocket::{serde::json::Json, State};

/// # Open Direct Message
///
/// Open a DM with another user.
///
/// If the target is oneself, a saved messages channel is returned.
#[openapi(tag = "Direct Messaging")]
#[get("/<target>/dm")]
pub async fn open_dm(
    db: &State<Database>,
    mut user: User,
    target: Reference<'_>,
) -> Result<Json<v0::Channel>> {
    let target = target.as_user(db).await?;

    let mut query = DatabasePermissionQuery::new(db, &user).user(&target);
    calculate_user_permissions(&mut query)
        .await
        .throw_if_lacking_user_permission(UserPermission::SendMessage)?;

    // whoever is written to may answer
    user.allow_reply(db, &target).await?;

    Channel::create_dm(db, &user, &target)
        .await
        .map(Into::into)
        .map(Json)
}

#[cfg(test)]
mod test {
    use crate::{rocket, util::test::TestHarness};
    use murphy_database::{Member, Session, User};
    use murphy_models::v0;
    use rocket::http::{Header, Status};

    async fn set(harness: &TestHarness, session: &Session, messages: &str, requests: &str) {
        let response = harness
            .client
            .patch("/users/@me")
            .header(Header::new("X-Session-Token", session.token.clone()))
            .json(&json!({ "privacy": { "messages": messages, "requests": requests } }))
            .dispatch()
            .await;
        assert_eq!(response.status(), Status::Ok);
        let user: v0::User = response.into_json().await.unwrap();
        assert!(user.privacy.is_some());
    }

    /// Open a private chat and write something
    async fn write(harness: &TestHarness, session: &Session, to: &User) -> Status {
        let token = || Header::new("X-Session-Token", session.token.clone());
        let response = harness
            .client
            .get(format!("/users/{}/dm", to.id))
            .header(token())
            .dispatch()
            .await;
        if response.status() != Status::Ok {
            return response.status();
        }
        let dm: v0::Channel = response.into_json().await.unwrap();
        send(harness, session, dm.id()).await
    }

    async fn send(harness: &TestHarness, session: &Session, channel: &str) -> Status {
        harness
            .client
            .post(format!("/channels/{channel}/messages"))
            .header(Header::new("X-Session-Token", session.token.clone()))
            .json(&json!({ "content": "hello" }))
            .dispatch()
            .await
            .status()
    }

    async fn ask(harness: &TestHarness, session: &Session, to: &User) -> Status {
        harness
            .client
            .post("/users/friend")
            .header(Header::new("X-Session-Token", session.token.clone()))
            .json(&json!({ "username": format!("{}#{}", to.username, to.discriminator) }))
            .dispatch()
            .await
            .status()
    }

    #[rocket::async_test]
    async fn strangers_follow_the_privacy_settings() {
        let harness = TestHarness::new().await;
        let (_, me, my_user) = harness.new_user().await;
        let (_, stranger, stranger_user) = harness.new_user().await;

        // only friends at first
        assert_eq!(
            write(&harness, &stranger, &my_user).await,
            Status::Forbidden
        );

        // people from the same server
        set(&harness, &me, "Mutual", "Mutual").await;
        assert_eq!(
            write(&harness, &stranger, &my_user).await,
            Status::Forbidden
        );
        assert_eq!(ask(&harness, &stranger, &my_user).await, Status::Forbidden);

        let (server, channels) = harness.new_server(&my_user).await;
        Member::create(&harness.db, &server, &my_user, Some(channels.clone()))
            .await
            .unwrap();
        Member::create(&harness.db, &server, &stranger_user, Some(channels))
            .await
            .unwrap();
        assert_eq!(write(&harness, &stranger, &my_user).await, Status::Ok);

        // a chat that is open already closes again
        set(&harness, &me, "Friends", "Nobody").await;
        assert_eq!(
            write(&harness, &stranger, &my_user).await,
            Status::Forbidden
        );
        assert_eq!(ask(&harness, &stranger, &my_user).await, Status::Forbidden);

        set(&harness, &me, "Everyone", "Everyone").await;
        assert_eq!(write(&harness, &stranger, &my_user).await, Status::Ok);
        assert_eq!(ask(&harness, &stranger, &my_user).await, Status::Ok);
    }

    #[rocket::async_test]
    async fn strangers_may_answer_until_they_are_blocked() {
        let harness = TestHarness::new().await;
        let (_, me, my_user) = harness.new_user().await;
        let (_, other, other_user) = harness.new_user().await;
        set(&harness, &other, "Everyone", "Everyone").await;

        assert_eq!(write(&harness, &other, &my_user).await, Status::Forbidden);
        assert_eq!(write(&harness, &me, &other_user).await, Status::Ok);
        assert_eq!(write(&harness, &other, &my_user).await, Status::Ok);

        // changing the settings doesn't cut the conversation off
        set(&harness, &me, "Friends", "Everyone").await;
        assert_eq!(write(&harness, &other, &my_user).await, Status::Ok);

        for method in ["block", "unblock"] {
            let path = format!("/users/{}/block", other_user.id);
            let request = match method {
                "block" => harness.client.put(path),
                _ => harness.client.delete(path),
            };
            let response = request
                .header(Header::new("X-Session-Token", me.token.clone()))
                .dispatch()
                .await;
            assert_eq!(response.status(), Status::Ok);
            assert_eq!(write(&harness, &other, &my_user).await, Status::Forbidden);
        }
    }

    #[rocket::async_test]
    async fn others_do_not_see_the_settings() {
        let harness = TestHarness::new().await;
        let (_, me, my_user) = harness.new_user().await;
        let (_, other, _) = harness.new_user().await;
        set(&harness, &me, "Everyone", "Nobody").await;

        let response = harness
            .client
            .get(format!("/users/{}", my_user.id))
            .header(Header::new("X-Session-Token", other.token.clone()))
            .dispatch()
            .await;
        assert_eq!(response.status(), Status::Ok);
        let user: v0::User = response.into_json().await.unwrap();
        assert!(user.privacy.is_none());
    }
}
