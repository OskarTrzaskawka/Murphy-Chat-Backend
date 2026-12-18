use murphy_database::{Database, User};
use murphy_models::v0;
use murphy_result::Result;
use rocket::{serde::json::Json, State};
use rocket_empty::EmptyResponse;

/// # Fetch scheduled messages
///
/// Fetches your messages that are sent later, and those that could not be sent.
#[openapi(tag = "User Information")]
#[get("/@me/scheduled")]
pub async fn fetch_scheduled(
    db: &State<Database>,
    user: User,
) -> Result<Json<Vec<v0::ScheduledMessage>>> {
    let mut messages = vec![];
    for message in db.fetch_scheduled(&user.id).await? {
        messages.push(message.into_model().await);
    }
    Ok(Json(messages))
}

/// # Don't send a scheduled message
#[openapi(tag = "User Information")]
#[delete("/@me/scheduled/<message_id>")]
pub async fn delete_scheduled(
    db: &State<Database>,
    user: User,
    message_id: String,
) -> Result<EmptyResponse> {
    db.delete_scheduled(&user.id, &message_id)
        .await
        .map(|_| EmptyResponse)
}
