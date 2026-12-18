use murphy_database::{util::reference::Reference, Channel, Database, Invite, Member, User, UserStat, AMQP};
use murphy_models::v0::{self, InviteJoinResponse};
use murphy_result::{create_error, Result};
use rocket::{serde::json::Json, State};

use crate::util::automod;

/// # Join Invite
///
/// Join an invite by its ID
#[openapi(tag = "Invites")]
#[post("/<target>")]
pub async fn join(
    db: &State<Database>,
    amqp: &State<AMQP>,
    user: User,
    target: Reference<'_>,
) -> Result<Json<v0::InviteJoinResponse>> {
    if user.bot.is_some() {
        return Err(create_error!(IsBot));
    }

    user.can_acquire_server(db).await?;

    let invite = target.as_invite(db).await?;

    // Public servers and custom addresses use an unstored invite, so there's no use to consume
    let is_stored = db.fetch_invite(invite.code()).await.is_ok();

    if let Invite::Server { server, .. } = &invite {
        automod::check_join(db, &db.fetch_server(server).await?, &user).await?;
    }

    if is_stored && db.consume_invite_use(invite.code()).await?.is_none() {
        return Err(create_error!(NotFound));
    }

    match &invite {
        Invite::Server {
            server, creator, ..
        } => {
            let server = db.fetch_server(server).await?;
            let (_, channels) = Member::create(db, &server, &user, None).await?;

            // Each person counts for one inviter only, so joining again changes nothing
            if is_stored
                && *creator != user.id
                && db.set_invited_by(&user.id, creator).await.unwrap_or(false)
            {
                db.add_user_stat(creator, UserStat::Invited, 1).await.ok();
            }

            Ok(Json(InviteJoinResponse::Server {
                channels: channels.into_iter().map(|c| c.into()).collect(),
                server: server.into(db).await,
            }))
        }
        Invite::Group {
            channel, creator, ..
        } => {
            let mut channel = db.fetch_channel(channel).await?;
            channel.add_user_to_group(db, amqp, &user, creator).await?;
            if let Channel::Group { recipients, .. } = &channel {
                Ok(Json(InviteJoinResponse::Group {
                    users: User::fetch_many_ids_as_mutuals(db, &user, recipients).await?,
                    channel: channel.into(),
                }))
            } else {
                unreachable!()
            }
        }
    }
}

#[cfg(test)]
mod test {
    use crate::{rocket, util::test::TestHarness};
    use murphy_database::PartialServer;
    use murphy_models::v0::InviteJoinResponse;
    use rocket::http::Status;

    #[rocket::async_test]
    async fn success_join_discoverable_server_by_id() {
        let harness = TestHarness::new().await;
        let (_, _, owner) = harness.new_user().await;
        let (_, session, _) = harness.new_user().await;
        let (server, _) = harness.new_server(&owner).await;

        harness
            .db
            .update_server(
                &server.id,
                &PartialServer {
                    discoverable: Some(true),
                    ..Default::default()
                },
                vec![],
            )
            .await
            .expect("Failed to make server discoverable");

        let response = TestHarness::with_session(
            session,
            harness.client.post(format!("/invites/{}", server.id)),
        )
        .await;
        assert_eq!(response.status(), Status::Ok);
        let join: InviteJoinResponse = response.into_json().await.expect("`InviteJoinResponse`");
        match join {
            InviteJoinResponse::Server { server: joined, .. } => assert_eq!(joined.id, server.id),
            _ => unreachable!(),
        }
    }
}
