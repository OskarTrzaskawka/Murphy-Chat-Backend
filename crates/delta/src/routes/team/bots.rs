use murphy_database::{
    util::reference::Reference, Bot, Database, DiscoverRequestType, FieldsBot, PartialBot,
    TeamLogEntry, AMQP,
};
use murphy_models::v0::{self, BotDecision, TeamPermission};
use murphy_result::{create_error, Result};
use rocket::{serde::json::Json, State};
use rocket_empty::EmptyResponse;
use validator::Validate;

use super::{describe, skip, Page, PAGE};
use crate::util::team::TeamUser;

async fn describe_bot(db: &Database, bot: Bot) -> Result<v0::TeamBot> {
    let status = bot.listing_status(db).await?;
    Ok(v0::TeamBot {
        person: describe(db, db.fetch_user(&bot.id).await?).await?,
        owner: describe(db, db.fetch_user(&bot.owner).await?).await?,
        owner_bots: db.get_number_of_bots_by_user(&bot.owner).await? as u32,
        public: bot.public,
        verified: bot.verified,
        listed: status.listed,
        servers: status.servers,
        permissions: bot.default_permissions.unwrap_or_default(),
        request: bot.listing_request,
        listing: bot.listing,
    })
}

/// Bots that wait for somebody to check them
#[get("/bots")]
pub async fn waiting_bots(db: &State<Database>, team: TeamUser) -> Result<Json<Vec<v0::TeamBot>>> {
    team.may(TeamPermission::Bots)?;

    let mut bots = vec![];
    for bot in db.fetch_waiting_bots().await? {
        // one broken entry must not hide the others
        if let Ok(bot) = describe_bot(db, bot).await {
            bots.push(bot);
        }
    }
    Ok(Json(bots))
}

/// All bots, also by a part of their name or their id
#[get("/bots/all?<query>&<page>")]
pub async fn list_bots(
    db: &State<Database>,
    team: TeamUser,
    query: Option<&str>,
    page: Option<u32>,
) -> Result<Json<Page<v0::TeamBot>>> {
    team.may(TeamPermission::Bots)?;

    let query = query.unwrap_or_default().trim().trim_start_matches('@');
    if query.len() > 64 {
        return Err(create_error!(InvalidProperty));
    }
    if let Ok(bot) = db.fetch_bot(query).await {
        return Ok(Json(Page::single(vec![describe_bot(db, bot).await?])));
    }

    let (users, total) = db.search_users(query, true, skip(page), PAGE).await?;
    let mut items = vec![];
    for user in users {
        // one broken entry must not hide the others
        if let Ok(bot) = db.fetch_bot(&user.id).await {
            if let Ok(bot) = describe_bot(db, bot).await {
                items.push(bot);
            }
        }
    }
    Ok(Json(Page { items, total }))
}

#[get("/bots/<bot>")]
pub async fn fetch_bot(
    db: &State<Database>,
    team: TeamUser,
    bot: Reference<'_>,
) -> Result<Json<v0::TeamBot>> {
    team.may(TeamPermission::Bots)?;
    describe_bot(db, bot.as_bot(db).await?).await.map(Json)
}

#[post("/bots/<bot>", data = "<data>")]
pub async fn decide(
    db: &State<Database>,
    amqp: &State<AMQP>,
    team: TeamUser,
    bot: Reference<'_>,
    data: Json<v0::DataBotDecision>,
) -> Result<EmptyResponse> {
    team.may(TeamPermission::Bots)?;
    let data = data.into_inner();
    data.validate().map_err(|error| {
        create_error!(FailedValidation {
            error: error.to_string()
        })
    })?;

    let mut bot = bot.as_bot(db).await?;
    let owner = db.fetch_user(&bot.owner).await?;
    let name = db.fetch_user(&bot.id).await?.username;
    let reason = data.reason.filter(|reason| !reason.trim().is_empty());

    // nobody checks their own bot, that is what the others are for
    if owner.id == team.user.id && !team.rights.owner {
        return Err(create_error!(InvalidOperation));
    }
    // people have to know what went wrong
    if reason.is_none() && !matches!(data.decision, BotDecision::Approve) {
        return Err(create_error!(InvalidProperty));
    }

    let why = reason.clone().unwrap_or_default();
    let (action, message) = match data.decision {
        BotDecision::Approve => {
            let listing = bot
                .listing_request
                .clone()
                .ok_or_else(|| create_error!(NoEffect))?;
            db.delete_discover_ban(DiscoverRequestType::Bot, &bot.id)
                .await?;
            bot.update(
                db,
                PartialBot {
                    verified: Some(true),
                    discoverable: Some(true),
                    listing: Some(listing),
                    ..Default::default()
                },
                vec![FieldsBot::ListingRequest, FieldsBot::ListingAnswer],
            )
            .await?;
            (
                "bot_approve",
                format!("✅ **{name}** has been checked and is now in the public list.\n\n**{name}** został sprawdzony i jest już na publicznej liście."),
            )
        }
        BotDecision::Reject => {
            bot.update(
                db,
                PartialBot {
                    listing_answer: Some(why.clone()),
                    ..Default::default()
                },
                vec![FieldsBot::ListingRequest],
            )
            .await?;
            (
                "bot_reject",
                format!("**{name}** can't be in the public list yet. Change it and ask again in the settings of the bot.\n\n**{name}** nie może jeszcze trafić na publiczną listę. Popraw to i zgłoś bota ponownie w jego ustawieniach.\n\n> {why}"),
            )
        }
        BotDecision::Revoke => {
            db.delete_discover_ban(DiscoverRequestType::Bot, &bot.id)
                .await?;
            db.insert_discover_ban(DiscoverRequestType::Bot, &bot.id)
                .await?;
            bot.update(
                db,
                PartialBot {
                    verified: Some(false),
                    discoverable: Some(false),
                    listing_answer: Some(why.clone()),
                    ..Default::default()
                },
                vec![FieldsBot::ListingRequest],
            )
            .await?;
            (
                "bot_revoke",
                format!("**{name}** was taken out of the public list.\n\n**{name}** został usunięty z publicznej listy.\n\n> {why}"),
            )
        }
        BotDecision::ShutDown => {
            team.confirmed()?;
            team.may_touch(db, &owner).await?;
            bot.delete(db).await?;
            (
                "bot_shut_down",
                format!("**{name}** was deleted because it broke the rules.\n\n**{name}** został usunięty za łamanie zasad.\n\n> {why}"),
            )
        }
    };

    TeamLogEntry::write(db, &team.user, action, Some((&bot.id, &name)), reason).await?;
    // the decision stands even if the message doesn't arrive
    if let Err(error) = owner.send_system_dm(db, amqp, message).await {
        warn!("Could not tell {} about their bot: {error:?}", owner.id);
    }
    Ok(EmptyResponse)
}
