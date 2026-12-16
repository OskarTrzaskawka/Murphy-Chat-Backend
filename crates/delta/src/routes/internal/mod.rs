use rocket::Route;

#[cfg(test)]
mod account_events;
mod external_login;
mod fetch_account;
mod set_entitlement;

pub fn routes() -> Vec<Route> {
    routes![external_login::external_login, fetch_account::fetch_account, set_entitlement::set_entitlement]
}
