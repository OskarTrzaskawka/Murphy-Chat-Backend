use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use murphy_database::{Database, Server};
use murphy_models::v0::{self, ServerListOrder};
use murphy_result::{create_error, Result};
use once_cell::sync::Lazy;
use rocket::{futures::future::join_all, serde::json::Json, tokio::sync::Mutex, State};

/// Servers on one page
const PAGE: usize = 24;
/// The list is the same for everybody, so counting once a minute is enough
const KEEP: Duration = Duration::from_secs(60);
/// Above this we don't ask for everybody who is online
const COUNT_ONLINE: u32 = 5000;

type Listed = Arc<Vec<v0::ListedServer>>;
static LIST: Lazy<Mutex<Option<(Instant, Listed)>>> = Lazy::new(Default::default);

async fn describe(db: &Database, server: Server) -> Option<v0::ListedServer> {
    let members = db.fetch_member_count(&server.id).await.ok()? as u32;
    let online = if members <= COUNT_ONLINE {
        let ids: Vec<String> = db
            .fetch_all_members(&server.id)
            .await
            .ok()?
            .into_iter()
            .map(|member| member.id.user)
            .collect();
        murphy_presence::filter_online(&ids).await.len() as u32
    } else {
        0
    };

    let (premium, official) = (server.has_premium(), server.is_official());
    let listing = server.listing?;

    let tag = server.tag.filter(|_| premium);
    Some(v0::ListedServer {
        id: server.id,
        name: server.name,
        description: server.description?,
        icon: server.icon?.into(),
        banner: server.banner.map(Into::into),
        category: listing.category,
        language: listing.language,
        tags: listing.tags,
        members,
        online,
        premium,
        official,
        tag,
    })
}

async fn listed_servers(db: &Database) -> Result<Listed> {
    // whoever comes while we count waits for the result instead of counting too
    let mut list = LIST.lock().await;
    if let Some((since, servers)) = list.as_ref() {
        if !cfg!(test) && since.elapsed() < KEEP {
            return Ok(servers.clone());
        }
    }

    let servers = db
        .fetch_discoverable_servers()
        .await?
        .into_iter()
        .filter(Server::is_listed)
        .map(|server| describe(db, server));
    let servers: Listed = Arc::new(join_all(servers).await.into_iter().flatten().collect());
    *list = Some((Instant::now(), servers.clone()));
    Ok(servers)
}

/// # List public servers
///
/// Anyone can look through this list, also without an account. Join one of them
/// by using its id as an invite.
#[openapi(tag = "Discover")]
#[get("/servers?<options..>")]
pub async fn list_servers(
    db: &State<Database>,
    options: v0::OptionsServerList,
) -> Result<Json<v0::ServerListResponse>> {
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

    let all = listed_servers(db).await?;
    let mut found: Vec<&v0::ListedServer> = all
        .iter()
        .filter(|server| {
            options
                .category
                .as_ref()
                .is_none_or(|category| format!("{:?}", server.category) == *category)
                && options
                    .language
                    .as_ref()
                    .is_none_or(|language| server.language == *language)
                && (words.is_empty() || {
                    let text = format!(
                        "{} {} {}",
                        server.name,
                        server.description,
                        server.tags.join(" ")
                    )
                    .to_lowercase();
                    words.iter().all(|word| text.contains(word))
                })
        })
        .collect();

    match options.order.unwrap_or(ServerListOrder::Popular) {
        // ids begin with the time at which something was created
        ServerListOrder::New => found.sort_by(|a, b| b.id.cmp(&a.id)),
        ServerListOrder::Active => found.sort_by_key(|s| std::cmp::Reverse((s.online, s.members))),
        ServerListOrder::Popular => found.sort_by_key(|s| {
            std::cmp::Reverse((s.official, s.premium, s.members, s.online))
        }),
    }

    Ok(Json(v0::ServerListResponse {
        total: found.len() as u32,
        servers: found
            .into_iter()
            .skip(options.skip.unwrap_or_default())
            .take(PAGE)
            .cloned()
            .collect(),
    }))
}

#[cfg(test)]
mod test;
