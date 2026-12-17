use rocket::Route;

#[cfg(test)]
mod account_events;
mod discord_link;
mod external_login;
mod fetch_account;
mod set_entitlement;

pub fn routes() -> Vec<Route> {
    routes![discord_link::set_discord_link, discord_link::remove_discord_link, external_login::external_login, fetch_account::fetch_account, set_entitlement::set_entitlement]
}
