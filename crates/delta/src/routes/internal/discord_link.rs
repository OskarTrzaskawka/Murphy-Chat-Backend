use murphy_database::{Database, DiscordLink, User};
use murphy_result::{create_error, Result};
use rocket::State;
use rocket_empty::EmptyResponse;

use crate::util::entitlement_issuer::EntitlementIssuer;

/// Remember which account on Discord belongs to somebody, so that the team can
/// be let in by it. Only the service that asks Discord may say so.
#[put("/users/<user_id>/discord/<discord_id>")]
pub async fn set_discord_link(
    db: &State<Database>,
    _issuer: EntitlementIssuer,
    user_id: &str,
    discord_id: &str,
) -> Result<EmptyResponse> {
    if !(17..=20).contains(&discord_id.len()) || !discord_id.bytes().all(|b| b.is_ascii_digit()) {
        return Err(create_error!(InvalidProperty));
    }

    let user: User = db.fetch_user(user_id).await?;
    db.delete_discord_links(&user.id).await?;
    db.set_discord_link(&DiscordLink {
        id: discord_id.to_string(),
        user: user.id,
    })
    .await
    .map(|_| EmptyResponse)
}

#[delete("/users/<user_id>/discord")]
pub async fn remove_discord_link(
    db: &State<Database>,
    _issuer: EntitlementIssuer,
    user_id: &str,
) -> Result<EmptyResponse> {
    db.delete_discord_links(user_id)
        .await
        .map(|_| EmptyResponse)
}
