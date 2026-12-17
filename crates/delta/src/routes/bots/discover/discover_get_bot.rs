use murphy_database::{util::reference::Reference, Database, User};
use murphy_models::v0;
use murphy_result::{create_error, Result};
use rocket::{serde::json::Json, State};

/// # Check the public list
///
/// Says whether a bot is in the list, and what it still needs if it isn't.
#[openapi(tag = "Discover")]
#[get("/<bot>/discover")]
pub async fn discover_get_bot(
    db: &State<Database>,
    bot: Reference<'_>,
    user: User,
) -> Result<Json<v0::BotListingStatus>> {
    let bot = bot.as_bot(db).await?;
    if bot.owner != user.id {
        return Err(create_error!(NotOwner));
    }

    Ok(Json(bot.listing_status(db).await?))
}
