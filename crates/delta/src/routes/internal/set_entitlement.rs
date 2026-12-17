use murphy_database::{
    Database, Entitlement, Member, Server, events::client::EventV1, iso8601_timestamp::Timestamp,
};
use murphy_models::v0;
use murphy_result::{ErrorType, Result, create_error};
use rocket::{State, serde::json::Json};

use crate::util::entitlement_issuer::EntitlementIssuer;

/// # Set Entitlement
///
/// Set an entitlement on a user, replacing any entry with the same key.
///
/// The write only applies if its revision is greater than the stored revision,
/// so retried or out-of-order requests never move an entitlement backwards.
/// Responds with the entitlement stored after the call, which carries a newer
/// revision than the request if the request was stale.
///
/// A time in the past for `expires_at` revokes the entitlement. An applied
/// write sends the user an `EntitlementsUpdate` event.
///
/// This is intentionally left out of the OpenAPI docs.
/// It uses the config key api.entitlements.issuers to determine access. This is intended for server to server communication.
#[put("/users/<user_id>/entitlements/<key>", data = "<data>")]
pub async fn set_entitlement(
    db: &State<Database>,
    issuer: EntitlementIssuer,
    user_id: &str,
    key: &str,
    data: Json<v0::DataSetEntitlement>,
) -> Result<Json<v0::Entitlement>> {
    let key = v0::EntitlementKey::from_id(key).ok_or_else(|| create_error!(InvalidOperation))?;
    let data = data.into_inner();

    let entitlement = Entitlement {
        key,
        expires_at: data.expires_at,
        revision: data.revision,
        source: issuer.0,
        since: data.since,
        updated_at: Timestamp::now_utc(),
    };

    let stored = db
        .set_user_entitlement(user_id, &entitlement)
        .await
        .map_err(|error| match error.error_type {
            ErrorType::NotFound => create_error!(UnknownUser),
            _ => error,
        })?;

    if stored.revision != entitlement.revision {
        info!(
            "Ignored stale {} entitlement for {user_id} (revision {} <= {})",
            key.slug(),
            entitlement.revision,
            stored.revision
        );
    } else {
        let user = db.fetch_user(user_id).await?;
        EventV1::EntitlementsUpdate {
            entitlements: user
                .active_entitlements()
                .await
                .into_iter()
                .map(Into::into)
                .collect(),
        }
        .p(user_id.to_string())
        .await;

        // the next renewal tries again, so this must not fail the request
        if let Err(error) = Server::sync_premium(db, &user).await {
            warn!("Could not share Premium with the servers of {user_id}: {error:?}");
        }
        if let Err(error) = Member::sync_automatic_roles(db, &user).await {
            warn!("Could not update the roles of {user_id}: {error:?}");
        }
    }

    Ok(Json(stored.into()))
}

#[cfg(test)]
mod test;
