use murphy_database::{util::reference::Reference, Database, User};
use murphy_models::v0;
use murphy_result::Result;
use rocket::{serde::json::Json, State};

/// # Wear tag
///
/// Wear the tag of a server next to your name. Remove the field `Tag` of your
/// account to take it off.
#[openapi(tag = "User Information")]
#[put("/@me/tag", data = "<data>")]
pub async fn wear_tag(
    db: &State<Database>,
    mut user: User,
    data: Json<v0::DataWearTag>,
) -> Result<Json<v0::User>> {
    let server = Reference::from_unchecked(&data.server).as_server(db).await?;
    user.wear_tag(db, &server).await?;
    Ok(Json(user.into_self(false).await))
}
