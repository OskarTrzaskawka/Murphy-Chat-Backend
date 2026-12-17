use murphy_database::{util::reference::Reference, Database, FieldsBot, PartialBot, User};
use murphy_models::v0;
use murphy_result::{create_error, Result};
use rocket::{serde::json::Json, State};
use validator::Validate;

/// # Add bot to the public list
///
/// Somebody on the Murphy team checks it first. Doing this again asks for a
/// change, and until then the list shows what it did before.
#[openapi(tag = "Discover")]
#[put("/<bot>/discover", data = "<data>")]
pub async fn discover_add_bot(
    db: &State<Database>,
    bot: Reference<'_>,
    user: User,
    data: Json<v0::BotListing>,
) -> Result<Json<v0::BotListingStatus>> {
    let mut data = data.into_inner();
    data.description = data.description.trim().to_string();
    data.validate().map_err(|error| {
        create_error!(FailedValidation {
            error: error.to_string()
        })
    })?;

    data.tags = data
        .tags
        .iter()
        .map(|tag| tag.trim().trim_start_matches('#').to_lowercase())
        .filter(|tag| !tag.is_empty())
        .collect();
    if !data
        .languages
        .iter()
        .all(|language| language.len() == 2 && language.bytes().all(|b| b.is_ascii_lowercase()))
        || data
            .tags
            .iter()
            .any(|tag| tag.chars().count() > 20 || tag.chars().any(char::is_control))
    {
        return Err(create_error!(InvalidProperty));
    }

    let mut bot = bot.as_bot(db).await?;
    if bot.owner != user.id {
        return Err(create_error!(NotOwner));
    }

    let status = bot.listing_status(db).await?;
    if status.banned {
        return Err(create_error!(Banned));
    }
    if !status.qualifies {
        return Err(create_error!(InvalidOperation));
    }

    // bots of our own team don't have to wait for themselves
    let (partial, remove) = if bot.is_official(db).await? {
        (
            PartialBot {
                discoverable: Some(true),
                verified: Some(true),
                listing: Some(data),
                ..Default::default()
            },
            vec![FieldsBot::ListingRequest, FieldsBot::ListingAnswer],
        )
    } else {
        (
            PartialBot {
                listing_request: Some(data),
                ..Default::default()
            },
            vec![FieldsBot::ListingAnswer],
        )
    };
    bot.update(db, partial, remove).await?;

    Ok(Json(bot.listing_status(db).await?))
}
