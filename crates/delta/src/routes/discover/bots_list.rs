use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use murphy_database::{Bot, Database};
use murphy_models::v0;
use murphy_result::{create_error, Result};
use once_cell::sync::Lazy;
use rocket::{futures::future::join_all, serde::json::Json, tokio::sync::Mutex, State};

/// Bots on one page
const PAGE: usize = 24;
/// The list is the same for everybody, so counting once a minute is enough
const KEEP: Duration = Duration::from_secs(60);

type Listed = Arc<Vec<v0::ListedBot>>;
static LIST: Lazy<Mutex<Option<(Instant, Listed)>>> = Lazy::new(Default::default);

async fn describe(db: &Database, bot: Bot) -> Option<v0::ListedBot> {
    let status = bot.listing_status(db).await.ok()?;
    if !status.listed || status.banned {
        return None;
    }

    let official = bot.is_official(db).await.ok()?;
    let user = db.fetch_user(&bot.id).await.ok()?;
    let listing = bot.listing?;

    Some(v0::ListedBot {
        online: murphy_presence::is_online(&bot.id).await,
        id: bot.id,
        name: user.display_name.unwrap_or(user.username),
        avatar: user.avatar?.into(),
        banner: user
            .profile
            .and_then(|profile| profile.background)
            .map(Into::into),
        description: listing.description,
        category: listing.category,
        languages: listing.languages,
        tags: listing.tags,
        servers: status.servers,
        official,
    })
}

async fn listed_bots(db: &Database) -> Result<Listed> {
    // whoever comes while we count waits for the result instead of counting too
    let mut list = LIST.lock().await;
    if let Some((since, bots)) = list.as_ref() {
        if !cfg!(test) && since.elapsed() < KEEP {
            return Ok(bots.clone());
        }
    }

    let bots = db
        .fetch_discoverable_bots()
        .await?
        .into_iter()
        .map(|bot| describe(db, bot));
    let bots: Listed = Arc::new(join_all(bots).await.into_iter().flatten().collect());
    *list = Some((Instant::now(), bots.clone()));
    Ok(bots)
}

/// # List public bots
///
/// Anyone can look through this list, also without an account.
#[openapi(tag = "Discover")]
#[get("/bots?<options..>")]
pub async fn list_bots(
    db: &State<Database>,
    options: v0::OptionsBotList,
) -> Result<Json<v0::BotListResponse>> {
    if options.query.as_ref().is_some_and(|query| query.len() > 100) {
        return Err(create_error!(InvalidProperty));
    }

    let words: Vec<String> = options
        .query
        .unwrap_or_default()
        .to_lowercase()
        .split_whitespace()
        .map(ToString::to_string)
        .collect();

    let all = listed_bots(db).await?;
    let mut found: Vec<&v0::ListedBot> = all
        .iter()
        .filter(|bot| {
            options
                .category
                .as_ref()
                .is_none_or(|category| format!("{:?}", bot.category) == *category)
                && options
                    .language
                    .as_ref()
                    .is_none_or(|language| bot.languages.contains(language))
                && (words.is_empty() || {
                    let text =
                        format!("{} {} {}", bot.name, bot.description, bot.tags.join(" "))
                            .to_lowercase();
                    words.iter().all(|word| text.contains(word))
                })
        })
        .collect();

    if options.newest.unwrap_or_default() {
        // ids begin with the time at which something was created
        found.sort_by(|a, b| b.id.cmp(&a.id));
    } else {
        found.sort_by_key(|bot| std::cmp::Reverse((bot.official, bot.servers, bot.online)));
    }

    Ok(Json(v0::BotListResponse {
        total: found.len() as u32,
        bots: found
            .into_iter()
            .skip(options.skip.unwrap_or_default())
            .take(PAGE)
            .cloned()
            .collect(),
    }))
}

#[cfg(test)]
mod test;
