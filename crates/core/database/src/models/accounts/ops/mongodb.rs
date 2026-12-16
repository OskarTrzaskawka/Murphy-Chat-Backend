use crate::util::encryption::data_key;
use crate::{hash_token, AbstractAccounts, Account, MongoDb, Totp};
use bson::{to_bson, to_document};
use iso8601_timestamp::{Duration, Timestamp};
use mongodb::options::{
    Collation, CollationStrength, FindOneAndUpdateOptions, FindOneOptions, ReturnDocument,
    UpdateOptions,
};
use murphy_result::Result;

const COL: &str = "accounts";

impl Account {
    /// Change every secret for two-step login
    fn map_secrets(&mut self, change: impl Fn(&str, &str) -> Result<String>) -> Result<()> {
        if let Totp::Pending { secret } | Totp::Enabled { secret } = &mut self.mfa.totp_token {
            *secret = change(secret, &self.id)?;
        }
        for code in &mut self.mfa.recovery_codes {
            *code = change(code, &self.id)?;
        }
        Ok(())
    }
}

/// Make the secrets of an account usable again
async fn open(mut account: Account) -> Result<Account> {
    let key = data_key().await;
    account.map_secrets(|text, id| Ok(key.decrypt(text, id)))?;
    Ok(account)
}

#[async_trait]
impl AbstractAccounts for MongoDb {
    /// Find account by id
    async fn fetch_account(&self, id: &str) -> Result<Account> {
        open(query!(self, find_one_by_id, COL, id)?.ok_or_else(|| create_error!(UnknownUser))?).await
    }

    /// Find account by normalised email
    async fn fetch_account_by_normalised_email(
        &self,
        normalised_email: &str,
    ) -> Result<Option<Account>> {
        let account: Option<Account> = query!(
            self,
            find_one_with_options,
            COL,
            doc! {
                "email_normalised": normalised_email
            },
            FindOneOptions::builder()
                .collation(
                    Collation::builder()
                        .locale("en")
                        .strength(CollationStrength::Secondary)
                        .build(),
                )
                .build()
        )?;

        match account {
            Some(account) => open(account).await.map(Some),
            None => Ok(None),
        }
    }

    /// Find account with active pending email verification
    async fn fetch_account_with_email_verification(&self, token: &str) -> Result<Account> {
        let account = query!(
            self,
            find_one,
            COL,
            doc! {
                "verification.token": token,
                "verification.expiry": {
                    "$gte": to_bson(&Timestamp::now_utc()).unwrap()
                }
            }
        )?
        .ok_or_else(|| create_error!(InvalidToken))?;

        open(account).await
    }

    /// Find account with active password reset
    async fn fetch_account_with_password_reset(&self, token: &str) -> Result<Account> {
        let account = query!(
            self,
            find_one,
            COL,
            doc! {
                "password_reset.token": hash_token(token),
                "password_reset.expiry": {
                    "$gte": to_bson(&Timestamp::now_utc()).unwrap()
                }
            }
        )?
        .ok_or_else(|| create_error!(InvalidToken))?;

        open(account).await
    }

    /// Find account with active deletion token
    async fn fetch_account_with_deletion_token(&self, token: &str) -> Result<Account> {
        let account = query!(
            self,
            find_one,
            COL,
            doc! {
                "deletion.token": hash_token(token),
                "deletion.expiry": {
                    "$gte": to_bson(&Timestamp::now_utc()).unwrap()
                }
            }
        )?
        .ok_or_else(|| create_error!(InvalidToken))?;

        open(account).await
    }

    /// Find accounts which are due to be deleted
    async fn fetch_accounts_due_for_deletion(&self) -> Result<Vec<Account>> {
        let accounts: Vec<Account> = query!(
            self,
            find,
            COL,
            doc! {
                "deletion.status": "Scheduled",
                "deletion.after": {
                    "$lte": to_bson(&Timestamp::now_utc()).unwrap()
                }
            }
        )?;

        futures::future::try_join_all(accounts.into_iter().map(open)).await
    }

    /// Delete accounts whose email was never verified
    async fn delete_unverified_accounts(&self, created_before: &str) -> Result<usize> {
        self.col::<Account>(COL)
            .delete_many(doc! {
                "_id": { "$lt": created_before },
                "verification.status": "Pending"
            })
            .await
            .map_err(|_| create_database_error!("delete_many", COL))
            .map(|result| result.deleted_count as usize)
    }

    // Save account
    async fn save_account(&self, account: &Account) -> Result<()> {
        let key = data_key().await;
        let mut account = account.clone();
        account.map_secrets(|text, id| key.encrypt(text, id))?;
        account.hash_email_tokens();

        self.col::<Account>(COL)
            .update_one(
                doc! {
                    "_id": &account.id
                },
                doc! {
                    "$set": to_document(&account).map_err(|_| create_database_error!("to_document", COL))?
                },
            )
            .with_options(UpdateOptions::builder().upsert(true).build())
            .await
            .map_err(|_| create_database_error!("find_one", COL))
            .map(|_| ())
    }

    async fn bump_lockout_count(&self, id: &str) -> Result<Account> {
        let now = Timestamp::now_utc();

        let account = self
            .col::<Account>(COL)
            .find_one_and_update(
                doc! {
                    "_id": id
                },
                vec![
                    doc! {
                        "$set": {
                            "lockout.attempts": {
                                "$add": [{ "$ifNull": ["$lockout.attempts", 0] }, 1]
                            }
                        }
                    },
                    doc! {
                        "$set": {
                            "lockout.expiry": {
                                "$switch": {
                                    "branches": [
                                        {
                                            "case": { "$gte": ["$lockout.attempts", 5] },
                                            "then": to_bson(&(now + Duration::hours(1))).expect("bson time error")
                                        },
                                        {
                                            "case": { "$eq": ["$lockout.attempts", 4] },
                                            "then": to_bson(&(now + Duration::minutes(5))).expect("bson time error")
                                        },
                                        {
                                            "case": { "$eq": ["$lockout.attempts", 3] },
                                            "then": to_bson(&(now + Duration::minutes(1))).expect("bson time error")
                                        }
                                    ],
                                    "default": null
                                }
                            }
                        }
                    },
                ],
            )
            .with_options(
                FindOneAndUpdateOptions::builder()
                    .return_document(ReturnDocument::After)
                    .build(),
            )
            .await
            .map_err(|_| create_database_error!("find_one_and_update", COL))?
            .ok_or_else(|| create_error!(UnknownUser))?;

        open(account).await
    }
}

#[cfg(test)]
mod tests {
    use bson::Document;
    use iso8601_timestamp::{Duration, Timestamp};
    use lapin::{options::ExchangeDeclareOptions, types::FieldTable, ExchangeKind};

    use crate::{Account, Database, PasswordReset, Totp};

    #[tokio::test]
    async fn secrets_are_not_readable_in_the_database() {
        database_test!(|db| async move {
            let Database::MongoDb(mongo) = &db else { return };

            let mut account = Account::new(
                &db,
                "secrets@validemail.com".to_string(),
                "password_insecure".to_string(),
                false,
            )
            .await
            .unwrap();
            account.mfa.totp_token = Totp::Enabled {
                secret: "TOTPSECRET".to_string(),
            };
            account.mfa.recovery_codes = vec!["abcde-fghij".to_string()];
            account.password_reset = Some(PasswordReset {
                token: "reset token".to_string(),
                expiry: Timestamp::now_utc() + Duration::hours(1),
            });
            db.save_account(&account).await.unwrap();

            let stored = mongo
                .col::<Document>("accounts")
                .find_one(doc! { "_id": &account.id })
                .await
                .unwrap()
                .unwrap()
                .to_string();
            for secret in ["TOTPSECRET", "abcde-fghij", "reset token"] {
                assert!(!stored.contains(secret), "{secret}");
            }

            let found = db
                .fetch_account_with_password_reset("reset token")
                .await
                .unwrap();
            assert_eq!(found.mfa, account.mfa);

            // saving it again changes nothing
            db.save_account(&found).await.unwrap();
            let found = db.fetch_account(&account.id).await.unwrap();
            assert_eq!(found.mfa, account.mfa);
            assert!(db
                .fetch_account_with_password_reset("reset token")
                .await
                .is_ok());
        });
    }
}
