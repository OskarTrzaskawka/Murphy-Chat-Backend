use murphy_database::{util::reference::Reference, Database, DiscoverRequestType, FieldsBot, PartialBot, User};
use murphy_result::{create_error, Result};
use rocket::State;
use rocket_empty::EmptyResponse;

/// # Remove bot from the public list
///
/// The Murphy team can also do this to other bots, which then can't come back.
#[openapi(tag = "Discover")]
#[delete("/<bot>/discover")]
pub async fn discover_remove_bot(
    db: &State<Database>,
    bot: Reference<'_>,
    user: User,
) -> Result<EmptyResponse> {
    let mut bot = bot.as_bot(db).await?;
    if bot.owner != user.id {
        if !user.is_team() {
            return Err(create_error!(NotOwner));
        }
        db.insert_discover_ban(DiscoverRequestType::Bot, &bot.id)
            .await?;
    }

    bot.update(
        db,
        PartialBot {
            discoverable: Some(false),
            ..Default::default()
        },
        vec![FieldsBot::ListingRequest],
    )
    .await
    .map(|_| EmptyResponse)
}
