//! Login to an account
//! POST /session/login
use std::time::Duration;

use iso8601_timestamp::Timestamp;
use murphy_database::{
    util::{
        email::normalise_email,
        password::{assert_safe, hash_password, is_outdated, pretend_to_verify},
    },
    Database, EmailVerification, MFATicket,
};
use murphy_models::v0;
use murphy_result::{create_error, Result};
use rocket::serde::json::Json;
use rocket::State;
use tokio::time::sleep;

/// # Login
///
/// Login to an account.
#[openapi(tag = "Session")]
#[post("/login", data = "<data>")]
pub async fn login(
    db: &State<Database>,
    data: Json<v0::DataLogin>,
) -> Result<Json<v0::ResponseLogin>> {
    // Random jitter from 0-1000ms
    sleep(Duration::from_millis(
        (rand::random::<f32>() * 1000.) as u64,
    ))
    .await;

    let (account, name) = match data.into_inner() {
        v0::DataLogin::Email {
            email,
            password,
            friendly_name,
        } => {
            // Try to find the account we want
            let email_normalised = normalise_email(email);

            // Lookup the email in database
            if let Some(mut account) = db
                .fetch_account_by_normalised_email(&email_normalised)
                .await?
            {
                // Check for account lockout
                if let Some(lockout) = &account.lockout {
                    if let Some(expiry) = lockout.expiry {
                        if expiry > Timestamp::now_utc() {
                            db.bump_lockout_count(&account.id).await?;
                            return Err(create_error!(LockedOut));
                        }
                    }
                }

                // Verify the password is correct.
                if let Err(err) = account.verify_password(&password) {
                    db.bump_lockout_count(&account.id).await?;
                    return Err(err);
                }

                // Only someone who knows the password may learn more about the account
                if let EmailVerification::Pending { .. } = account.verification {
                    return Err(create_error!(UnverifiedAccount));
                }

                // Make sure password has not been compromised
                assert_safe(&password).await?;

                // Bring passwords that were hashed with older settings up to date
                if is_outdated(&account.password) {
                    account.password = hash_password(password)?;
                    account.save(db).await?;
                }

                // Check whether an MFA step is required
                if account.mfa.is_active() {
                    // Create a new ticket
                    let mut ticket = MFATicket::new(account.id, false);
                    ticket.populate(&account.mfa).await;
                    ticket.save(db).await?;

                    // Return applicable methods
                    return Ok(Json(v0::ResponseLogin::MFA {
                        ticket: ticket.token,
                        allowed_methods: account
                            .mfa
                            .get_methods()
                            .into_iter()
                            .map(Into::into)
                            .collect(),
                    }));
                }

                // No MFA, clear lockout information if present
                if account.lockout.is_some() {
                    account.lockout = None;
                    account.save(db).await?;
                }

                (account, friendly_name)
            } else {
                pretend_to_verify(&password);
                return Err(create_error!(InvalidCredentials));
            }
        }
        v0::DataLogin::MFA {
            mfa_ticket,
            mfa_response,
            friendly_name,
        } => {
            // Resolve the MFA ticket
            let ticket = &mut db.fetch_ticket_by_token(&mfa_ticket).await?;

            // Find the corresponding account
            let mut account = db.fetch_account(&ticket.account_id).await?;

            // Check for account lockout
            if let Some(lockout) = &account.lockout {
                if let Some(expiry) = lockout.expiry {
                    if expiry > Timestamp::now_utc() {
                        db.bump_lockout_count(&account.id).await?;
                        return Err(create_error!(LockedOut));
                    }
                }
            }

            // Verify the MFA response
            if let Some(mfa_response) = mfa_response {
                if let Err(err) = account
                    .consume_mfa_response(db, mfa_response, Some(ticket))
                    .await
                {
                    // MFA failures count towards lockout
                    db.bump_lockout_count(&account.id).await?;
                    return Err(err);
                }
            } else if !ticket.authorised {
                return Err(create_error!(InvalidToken));
            }

            // MFA passed, clear lockout information if present
            if account.lockout.is_some() {
                account.lockout = None;
                account.save(db).await?;
            }

            (account, friendly_name)
        }
    };

    // Generate a session name
    let name = name.unwrap_or_else(|| "Unknown".to_string());

    // Prevent disabled accounts from logging in
    if account.disabled {
        return Ok(Json(v0::ResponseLogin::Disabled {
            user_id: account.id,
        }));
    }

    // Create and return a new session
    Ok(Json(v0::ResponseLogin::Success(
        account.create_session(db, name).await?.into(),
    )))
}

#[cfg(test)]
mod tests;
