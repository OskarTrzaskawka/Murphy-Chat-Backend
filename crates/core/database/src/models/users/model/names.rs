use super::*;

#[allow(clippy::disallowed_methods)]
/// Rules for usernames and the numbers behind them
impl User {
    /// Validate a username
    ///
    /// This will check if the username is a blocked name or contains a blocked pattern.
    pub(super) fn validate_username(username: &str) -> Result<()> {
        if User::looks_official(username) {
            return Err(create_error!(InvalidUsername));
        }

        User::validate_username_format(username)
    }

    /// Validate a username of someone who may look like us
    pub(super) fn validate_username_format(username: &str) -> Result<()> {
        if !USERNAME_CODEPOINT_REGEX.is_match(username)
            || !validator::validate_length(username, Some(2), Some(32), None)
        {
            return Err(create_error!(InvalidUsername));
        }

        if BLOCKED_USERNAME_PATTERNS.is_match(username) {
            return Err(create_error!(InvalidUsername));
        }

        Ok(())
    }

    /// Whether a name could make people think that it belongs to us
    ///
    /// Compares only the letters, so `m@urphy`, `mur.phy`, `mur1phy` and
    /// letters from other alphabets that look the same don't get around it.
    pub fn looks_official(name: &str) -> bool {
        const OFFICIAL: &[&str] = &[
            "admin",
            "administrator",
            "moderator",
            "official",
            "staff",
            "support",
            "system",
        ];

        // signs first, because some of them would turn into letters below
        let name: String = name.chars().filter(|c| c.is_alphanumeric()).collect();
        let name = match decancer::cure(&name, decancer::Options::default()) {
            Ok(cured) => cured.to_string(),
            Err(_) => name,
        }
        .to_lowercase();

        let letters: String = name.chars().filter(|c| c.is_alphabetic()).collect();
        OFFICIAL.contains(&letters.as_str())
            || [&name, &letters]
                .iter()
                .any(|name| OUR_NAME.is_match(name))
    }

    /// Whether this is someone from our team, or a bot that belongs to them
    pub async fn may_look_official(&self, db: &Database) -> Result<bool> {
        match &self.bot {
            Some(bot) => Ok(db.fetch_user(&bot.owner).await?.is_team()),
            None => Ok(self.is_team()),
        }
    }

    /// Whether nobody uses this name yet, ignoring the number that follows it
    pub async fn is_username_free(db: &Database, username: &str) -> Result<bool> {
        let username = User::sanitise_username(username).await?;
        User::validate_username(&username)?;

        Ok(db.fetch_discriminators_in_use(&username).await?.is_empty())
    }

    /// Find up to five free names similar to the given one
    pub async fn suggest_usernames(db: &Database, username: &str) -> Result<Vec<String>> {
        let base: String = User::sanitise_username(username)
            .await?
            .chars()
            .take(24)
            .collect();

        let mut suggestions: Vec<String> = Vec::new();
        for attempt in 0..20 {
            let number = rand::random::<u32>();
            let name = match attempt {
                0 => format!("{base}_"),
                1 => format!("its.{base}"),
                2 => format!("{base}.chat"),
                3 | 4 => format!("{base}{}", 10 + number % 90),
                _ => format!("{base}{}", 1000 + number % 9000),
            };

            if !suggestions.contains(&name)
                && User::is_username_free(db, &name).await.unwrap_or(false)
            {
                suggestions.push(name);
            }

            if suggestions.len() == 5 {
                break;
            }
        }

        Ok(suggestions)
    }

    /// Sanitise a username
    ///
    /// This will clean up Unicode homoglyphs and pad to the min username length with underscores.
    pub(super) async fn sanitise_username(username: &str) -> Result<String> {
        let options = decancer::Options::default().retain_capitalization();
        let mut username = decancer::cure(username, options)
            .map_err(|_| create_error!(InvalidUsername))?
            .to_string();

        let config = murphy_config::config().await;
        let username_length_diff = config
            .api
            .users
            .min_username_length
            .saturating_sub(username.len());
        if username_length_diff > 0 {
            username.push_str(&"_".repeat(username_length_diff))
        }

        Ok(username)
    }

    /// Find a free discriminator for a given username
    pub async fn find_discriminator(
        db: &Database,
        username: &str,
        preferred: Option<(String, String)>,
    ) -> Result<String> {
        let search_space: &HashSet<String> = &DISCRIMINATOR_SEARCH_SPACE;
        let used_discriminators: HashSet<String> = db
            .fetch_discriminators_in_use(username)
            .await?
            .into_iter()
            .collect();

        let available_discriminators: Vec<&String> =
            search_space.difference(&used_discriminators).collect();

        if available_discriminators.is_empty() {
            return Err(create_error!(UsernameTaken));
        }

        if let Some((preferred, target_id)) = preferred {
            if available_discriminators.contains(&&preferred) {
                return Ok(preferred);
            } else {
                if db
                    .has_ratelimited(
                        &target_id,
                        crate::RatelimitEventType::DiscriminatorChange,
                        Duration::from_secs(60 * 60 * 24),
                        1,
                    )
                    .await?
                {
                    return Err(create_error!(DiscriminatorChangeRatelimited));
                }

                RatelimitEvent::create(
                    db,
                    target_id,
                    crate::RatelimitEventType::DiscriminatorChange,
                )
                .await?;
            }
        }

        let mut rng = rand::thread_rng();
        Ok(available_discriminators
            .choose(&mut rng)
            .expect("we can assert this has an element")
            .to_string())
    }

    /// Update a user's username
    pub async fn update_username(&mut self, db: &Database, username: String) -> Result<()> {
        let new_username = User::sanitise_username(&username).await?;
        if self.may_look_official(db).await? {
            User::validate_username_format(&new_username)?;
        } else {
            User::validate_username(&new_username)?;
        }

        if self.username.to_lowercase() == new_username.to_lowercase() {
            self.update(
                db,
                PartialUser {
                    username: Some(new_username),
                    ..Default::default()
                },
                vec![],
            )
            .await
        } else {
            self.update(
                db,
                PartialUser {
                    discriminator: Some(
                        User::find_discriminator(
                            db,
                            &new_username,
                            Some((self.discriminator.to_string(), self.id.clone())),
                        )
                        .await?,
                    ),
                    username: Some(new_username),
                    ..Default::default()
                },
                vec![],
            )
            .await
        }
    }
}
