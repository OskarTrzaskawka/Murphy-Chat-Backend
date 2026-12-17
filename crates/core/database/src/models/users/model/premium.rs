use super::*;
use crate::Member;
use murphy_result::ErrorType;

#[allow(clippy::disallowed_methods)]
/// What people may do, and what they get for Murphy Premium
impl User {
    /// Badges this user has earned, see `level` for how they grow
    pub async fn awards(&self) -> Vec<v0::UserAward> {
        if self.bot.is_some() || self.id == SYSTEM_USER_ID {
            return vec![];
        }

        let stats = self.stats.clone().unwrap_or_default();
        let now = Timestamp::now_utc();
        let days = |since: Timestamp| now.duration_since(since).whole_days();

        let age = Ulid::from_str(&self.id)
            .map(|id| days(id.datetime().into()))
            .unwrap_or_default();
        let pioneer = stats
            .number
            .map(|number| 3 - level(number - 1, &[100, 1_000, NUMBERED_PEOPLE]))
            .unwrap_or_default();
        let premium = self
            .active_entitlements()
            .await
            .into_iter()
            .find(|entitlement| entitlement.key == EntitlementKey::UpcomingSubscription)
            .map(|entitlement| level(days(entitlement.since), &[0, 90, 180, 365, 730, 1_095]))
            .unwrap_or_default();

        [
            ("pioneer", pioneer),
            ("premium", premium),
            (
                "age",
                level(age, &[30, 182, 365, 730, 1_095, 1_460, 1_825, 2_555, 3_650]),
            ),
            (
                "messages",
                level(
                    stats.messages,
                    &[100, 1_000, 5_000, 10_000, 50_000, 100_000],
                ),
            ),
            (
                "voice",
                level(stats.voice / 60, &[1, 10, 50, 100, 500, 1_000]),
            ),
            ("stream", level(stats.stream / 60, &[1, 10, 50, 100, 500])),
            ("invited", level(stats.invited, &[1, 5, 10, 25, 50, 100])),
            (
                "community",
                level(stats.members, &[10, 50, 100, 500, 1_000, 10_000]),
            ),
        ]
        .into_iter()
        .filter(|(_, level)| *level > 0)
        .map(|(id, level)| v0::UserAward {
            id: id.to_string(),
            level,
        })
        .collect()
    }

    /// Colours and effects, which are part of Murphy Premium
    pub async fn active_look(&self) -> Option<v0::UserLook> {
        if self.look.is_some() && self.has_premium().await {
            self.look.clone().map(Into::into)
        } else {
            None
        }
    }

    /// Get limits for this user
    pub async fn limits(&self) -> FeaturesLimits {
        let config = config().await;
        if self.has_premium().await {
            return config.features.limits.premium;
        }

        if ulid::Ulid::from_str(&self.id)
            .expect("`ulid`")
            .datetime()
            .elapsed()
            .expect("time went backwards")
            <= Duration::from_secs(3600u64 * config.features.limits.global.new_user_hours as u64)
        {
            config.features.limits.new_user
        } else {
            config.features.limits.default
        }
    }

    /// Get limits for this user inside of a server, which are higher if it has
    /// Murphy Premium
    pub async fn limits_in(&self, server: Option<&Server>) -> FeaturesLimits {
        let mut limits = self.limits().await;
        if server.is_some_and(Server::has_premium) {
            let shared = config().await.features.limits.premium_server_members;
            limits.message_length = limits.message_length.max(shared.message_length);
            limits.message_attachments =
                limits.message_attachments.max(shared.message_attachments);
            let size = |of: [u32; 2]| of[0] * of[1];
            // zero means that there is no limit
            if size(limits.video_resolution) != 0
                && size(limits.video_resolution) < size(shared.video_resolution)
            {
                limits.video_resolution = shared.video_resolution;
            }
        }
        limits
    }

    /// Get limits for this user inside of a channel
    pub async fn limits_in_channel(&self, db: &Database, channel: &Channel) -> FeaturesLimits {
        let server = match channel.server() {
            Some(id) => db.fetch_server(id).await.ok(),
            None => None,
        };
        self.limits_in(server.as_ref()).await
    }

    /// Entitlements this user currently holds
    ///
    /// Includes entitlements granted to everyone through the config,
    /// unless one with the same key is stored on the user,
    /// in which case db takes precedence.
    pub async fn active_entitlements(&self) -> Vec<Entitlement> {
        let now = Timestamp::now_utc();
        let mut active: Vec<Entitlement> = self
            .entitlements
            .iter()
            .flatten()
            .filter(|entitlement| entitlement.expires_at > now)
            .cloned()
            .collect();

        for &key in granted_to_everyone().await {
            if active.iter().any(|entitlement| entitlement.key == key) {
                continue;
            }

            let created_at: Timestamp = Ulid::from_str(&self.id)
                .map(|id| id.datetime().into())
                .unwrap_or(Timestamp::UNIX_EPOCH);

            active.push(Entitlement {
                key,
                expires_at: FOREVER,
                revision: 0,
                source: "config".to_string(),
                since: created_at,
                updated_at: created_at,
            });
        }

        active
    }

    /// Whether this is one of the first 100 people who signed up
    pub fn is_pioneer(&self) -> bool {
        self.stats
            .as_ref()
            .and_then(|stats| stats.number)
            .is_some_and(|number| number <= 100)
    }

    /// Check whether this user has Murphy Premium right now
    pub async fn has_premium(&self) -> bool {
        self.has_entitlement(EntitlementKey::UpcomingSubscription)
            .await
    }

    /// When Murphy Premium ends, if this user has it
    pub async fn premium_until(&self) -> Option<Timestamp> {
        self.active_entitlements()
            .await
            .into_iter()
            .find(|entitlement| entitlement.key == EntitlementKey::UpcomingSubscription)
            .map(|entitlement| entitlement.expires_at)
    }

    /// Check whether this user currently holds an entitlement
    pub async fn has_entitlement(&self, key: EntitlementKey) -> bool {
        if granted_to_everyone().await.contains(&key) {
            return true;
        }

        let now = Timestamp::now_utc();
        self.entitlements
            .iter()
            .flatten()
            .any(|entitlement| entitlement.key == key && entitlement.expires_at > now)
    }

    /// Check if this user can acquire another server
    pub async fn can_acquire_server(&self, db: &Database) -> Result<()> {
        if db.fetch_server_count(&self.id).await? <= self.limits().await.servers {
            Ok(())
        } else {
            Err(create_error!(TooManyServers {
                max: self.limits().await.servers
            }))
        }
    }

    /// Give somebody an entitlement, for example Murphy Premium. A time in the
    /// past takes it away.
    /// @returns What is stored afterwards, which is newer than the given one if
    /// that one came too late
    pub async fn grant(db: &Database, id: &str, entitlement: Entitlement) -> Result<Entitlement> {
        let stored = db
            .set_user_entitlement(id, &entitlement)
            .await
            .map_err(|error| match error.error_type {
                ErrorType::NotFound => create_error!(UnknownUser),
                _ => error,
            })?;

        if stored.revision != entitlement.revision {
            info!(
                "Ignored stale {} entitlement for {id} (revision {} <= {})",
                entitlement.key.slug(),
                entitlement.revision,
                stored.revision
            );
            return Ok(stored);
        }

        let user = db.fetch_user(id).await?;
        EventV1::EntitlementsUpdate {
            entitlements: user
                .active_entitlements()
                .await
                .into_iter()
                .map(Into::into)
                .collect(),
        }
        .p(id.to_string())
        .await;

        // the next renewal tries again, so this must not fail the request
        if let Err(error) = Server::sync_premium(db, &user).await {
            warn!("Could not share Premium with the servers of {id}: {error:?}");
        }
        if let Err(error) = Member::sync_automatic_roles(db, &user).await {
            warn!("Could not update the roles of {id}: {error:?}");
        }

        Ok(stored)
    }

    /// Gets the user's badges along with calculating any dynamic badges
    pub async fn get_badges(&self) -> u32 {
        let config = config().await;
        let mut badges = self.badges.unwrap_or_default() as u32;
        if self.has_premium().await {
            badges |= UserBadges::ActiveSupporter as u32;
        }

        if let Some(cutoff) = config.api.users.early_adopter_cutoff
            && self.id != SYSTEM_USER_ID
            && Ulid::from_string(&self.id).unwrap().timestamp_ms() < cutoff
        {
            return badges + UserBadges::EarlyAdopter as u32;
        };

        badges
    }
}
