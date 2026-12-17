use murphy_database::{Database, TeamLogEntry, TeamMember};
use murphy_models::v0;
use murphy_result::{create_error, Result};
use rocket::{serde::json::Json, State};
use rocket_empty::EmptyResponse;
use validator::Validate;

use super::describe;
use crate::util::team::TeamUser;

async fn describe_member(db: &Database, member: TeamMember) -> Result<v0::TeamMember> {
    let person = match db.fetch_user(&member.id).await {
        Ok(user) => Some(describe(db, user).await?),
        Err(_) => None,
    };
    let needs_two_step = match db.fetch_account(&member.id).await {
        Ok(account) => !account.mfa.is_active(),
        Err(_) => true,
    };
    Ok(v0::TeamMember {
        person,
        needs_two_step,
        id: member.id,
        permissions: member.permissions as u32,
        note: member.note,
        added_by: member.added_by,
        added_at: member.added_at,
    })
}

#[get("/members")]
pub async fn list_members(
    db: &State<Database>,
    team: TeamUser,
) -> Result<Json<Vec<v0::TeamMember>>> {
    team.must_own()?;

    let mut members = vec![];
    for member in db.fetch_team().await? {
        members.push(describe_member(db, member).await?);
    }
    members.sort_by_key(|member| member.added_at);
    Ok(Json(members))
}

/// Let somebody in, by the id of their account or of their account on Discord
#[put("/members/<id>", data = "<data>")]
pub async fn save_member(
    db: &State<Database>,
    team: TeamUser,
    id: &str,
    data: Json<v0::DataTeamMember>,
) -> Result<Json<v0::TeamMember>> {
    team.must_own()?;
    team.confirmed()?;
    let data = data.into_inner();
    data.validate().map_err(|error| {
        create_error!(FailedValidation {
            error: error.to_string()
        })
    })?;

    let discord = id.strip_prefix("discord:").unwrap_or(id);
    let on_discord =
        (17..=20).contains(&discord.len()) && discord.bytes().all(|b| b.is_ascii_digit());
    let account = if on_discord {
        db.fetch_discord_link(discord).await?.map(|link| link.user)
    } else {
        Some(id.to_string())
    };

    let (key, name) = match account {
        Some(account) => {
            let user = db.fetch_user(&account).await?;
            if user.bot.is_some() || user.is_owner() {
                return Err(create_error!(InvalidOperation));
            }
            (account, user.username)
        }
        // they are let in as soon as they log in with it
        None => (format!("discord:{discord}"), format!("Discord {discord}")),
    };

    let member = TeamMember::new(key.clone(), data.permissions, data.note, &team.user);
    db.save_team_member(&member).await?;
    TeamLogEntry::write(
        db,
        &team.user,
        "team_save",
        Some((&key, &name)),
        Some(member.permissions.to_string()),
    )
    .await?;

    describe_member(db, member).await.map(Json)
}

#[delete("/members/<id>")]
pub async fn remove_member(
    db: &State<Database>,
    team: TeamUser,
    id: &str,
) -> Result<EmptyResponse> {
    team.must_own()?;
    team.confirmed()?;

    let member = db
        .fetch_team_member(id)
        .await?
        .ok_or_else(|| create_error!(NotFound))?;
    let name = match db.fetch_user(&member.id).await {
        Ok(user) => user.username,
        Err(_) => member.id.clone(),
    };
    db.delete_team_member(&member.id).await?;
    TeamLogEntry::write(
        db,
        &team.user,
        "team_remove",
        Some((&member.id, &name)),
        None,
    )
    .await
    .map(|_| EmptyResponse)
}
