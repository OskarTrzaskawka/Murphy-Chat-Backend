use revolt_rocket_okapi::revolt_okapi::openapi3::OpenApi;
use rocket::Route;

mod bots_list;
mod servers_list;

pub fn routes() -> (Vec<Route>, OpenApi) {
    openapi_get_routes_spec![servers_list::list_servers, bots_list::list_bots]
}
