use murphy_database::{util::reference::Reference, Database, PartialBot, User};
use murphy_models::v0;
use murphy_result::{create_error, Result};
use rocket::{serde::json::Json, State};
use validator::Validate;

/// # Add bot to the public list
///
/// It appears at once if it meets all requirements. Doing this again changes
/// how it is listed.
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

    bot.update(
        db,
        PartialBot {
            discoverable: Some(true),
            listing: Some(data),
            ..Default::default()
        },
        vec![],
    )
    .await?;

    Ok(Json(bot.listing_status(db).await?))
}
