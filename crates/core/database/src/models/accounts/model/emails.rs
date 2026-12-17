use super::*;

/// Codes and links that we send by email
impl Account {
    /// Send account verification email
    pub async fn start_email_verification(
        &mut self,
        db: &Database,
        language: EmailLanguage,
    ) -> Result<()> {
        let config = config().await;

        if !config.api.smtp.host.is_empty() {
            let templates = email_templates(language).await;

            let code = format!("{:06}", rand::random::<u32>() % 1_000_000);

            send_email(
                &config.api.smtp,
                self.email.clone(),
                &templates.verify,
                json!({
                    "email": self.email.clone(),
                    "code": code
                }),
            )?;

            self.verification = EmailVerification::Pending {
                token: code,
                expiry: Timestamp::now_utc()
                    .checked_add(Duration::seconds(VERIFICATION_CODE_LIFETIME))
                    .unwrap(),
            };
        } else {
            self.verification = EmailVerification::Verified;
        }

        self.save(db).await
    }

    /// Send account verification to new email
    pub async fn start_email_move(
        &mut self,
        db: &Database,
        new_email: String,
        language: EmailLanguage,
    ) -> Result<()> {
        // This method should and will never be called on an unverified account,
        // but just validate this just in case.
        if let EmailVerification::Pending { .. } = self.verification {
            return Err(create_error!(UnverifiedAccount));
        }

        let config = config().await;

        if !config.api.smtp.host.is_empty() {
            let templates = email_templates(language).await;

            let token = nanoid!(32);
            let url = format!("{}{}", templates.change_email.url, token);

            send_email(
                &config.api.smtp,
                new_email.clone(),
                &templates.change_email,
                json!({
                    "email": self.email.clone(),
                    "url": url
                }),
            )?;

            self.verification = EmailVerification::Moving {
                new_email,
                token,
                expiry: Timestamp::now_utc()
                    .checked_add(Duration::seconds(
                        config.api.smtp.expiry.expire_verification,
                    ))
                    .unwrap(),
            };
        } else {
            self.email_normalised = normalise_email(new_email.clone());
            self.email = new_email.clone();
            self.save(db).await?;

            publish_account_event(v0::AccountEvent::EmailChanged {
                user_id: self.id.clone(),
                email: new_email,
            })
            .await;

            return Ok(());
        }

        self.save(db).await
    }

    /// Send password reset email
    pub async fn start_password_reset(
        &mut self,
        db: &Database,
        existing_account: bool,
        language: EmailLanguage,
    ) -> Result<()> {
        let config = config().await;

        if !config.api.smtp.host.is_empty() {
            let templates = email_templates(language).await;

            let template = if existing_account {
                &templates.reset_existing
            } else {
                &templates.reset
            };

            let token = nanoid!(32);
            let url = format!("{}{}", template.url, token);

            send_email(
                &config.api.smtp,
                self.email.clone(),
                template,
                json!({
                    "email": self.email.clone(),
                    "url": url
                }),
            )?;

            self.password_reset = Some(PasswordReset {
                token,
                expiry: Timestamp::now_utc()
                    .checked_add(Duration::seconds(
                        config.api.smtp.expiry.expire_password_reset,
                    ))
                    .unwrap(),
            });
        } else {
            return Err(create_error!(OperationFailed));
        }

        self.save(db).await
    }

    /// Begin account deletion process by sending confirmation email
    ///
    /// If email verification is not on, the account will be marked for deletion instantly
    pub async fn start_account_deletion(
        &mut self,
        db: &Database,
        language: EmailLanguage,
    ) -> Result<()> {
        let config = config().await;

        if !config.api.smtp.host.is_empty() {
            let templates = email_templates(language).await;

            let token = nanoid!(32);
            let url = format!("{}{}", templates.deletion.url, token);

            send_email(
                &config.api.smtp,
                self.email.clone(),
                &templates.deletion,
                json!({
                    "email": self.email.clone(),
                    "url": url
                }),
            )?;

            self.deletion = Some(DeletionInfo::WaitingForVerification {
                token,
                expiry: Timestamp::now_utc()
                    .checked_add(Duration::seconds(
                        config.api.smtp.expiry.expire_password_reset,
                    ))
                    .unwrap(),
            });

            self.save(db).await
        } else {
            self.schedule_deletion(db).await
        }
    }

    /// Keep only hashes of the long tokens from emails, like with sessions
    pub(crate) fn hash_email_tokens(&mut self) {
        if let Some(reset) = &mut self.password_reset {
            reset.token = stored_token(&reset.token);
        }
        if let Some(DeletionInfo::WaitingForVerification { token, .. }) = &mut self.deletion {
            *token = stored_token(token);
        }
    }
}
