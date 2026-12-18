use super::*;

impl From<crate::UserPrivacy> for UserPrivacy {
    fn from(value: crate::UserPrivacy) -> Self {
        UserPrivacy {
            messages: match value.messages {
                crate::MessagePrivacy::Friends => MessagePrivacy::Friends,
                crate::MessagePrivacy::Mutual => MessagePrivacy::Mutual,
                crate::MessagePrivacy::Everyone => MessagePrivacy::Everyone,
            },
            requests: match value.requests {
                crate::RequestPrivacy::Everyone => RequestPrivacy::Everyone,
                crate::RequestPrivacy::Mutual => RequestPrivacy::Mutual,
                crate::RequestPrivacy::Nobody => RequestPrivacy::Nobody,
            },
        }
    }
}

impl From<UserPrivacy> for crate::UserPrivacy {
    fn from(value: UserPrivacy) -> Self {
        crate::UserPrivacy {
            messages: match value.messages {
                MessagePrivacy::Friends => crate::MessagePrivacy::Friends,
                MessagePrivacy::Mutual => crate::MessagePrivacy::Mutual,
                MessagePrivacy::Everyone => crate::MessagePrivacy::Everyone,
            },
            requests: match value.requests {
                RequestPrivacy::Everyone => crate::RequestPrivacy::Everyone,
                RequestPrivacy::Mutual => crate::RequestPrivacy::Mutual,
                RequestPrivacy::Nobody => crate::RequestPrivacy::Nobody,
            },
            replies: vec![],
        }
    }
}

impl From<crate::UserLook> for UserLook {
    fn from(value: crate::UserLook) -> Self {
        UserLook {
            colours: value.colours,
            frame: value.frame,
            name: value.name,
            font: value.font,
            effect: value.effect,
            border: value.border,
            plate: value.plate,
        }
    }
}

impl From<UserLook> for crate::UserLook {
    fn from(value: UserLook) -> Self {
        crate::UserLook {
            colours: value.colours,
            frame: value.frame,
            name: value.name,
            font: value.font,
            effect: value.effect,
            border: value.border,
            plate: value.plate,
        }
    }
}

impl crate::User {
    pub async fn into<'a, P>(self, db: &Database, perspective: P) -> User
    where
        P: Into<Option<&'a crate::User>>,
    {
        let perspective = perspective.into();
        let (relationship, can_see_profile) = if let Some(perspective) = perspective {
            let mut query = DatabasePermissionQuery::new(db, perspective).user(&self);

            if perspective.id == self.id {
                (RelationshipStatus::User, true)
            } else {
                (
                    perspective
                        .relations
                        .as_ref()
                        .map(|relations| {
                            relations
                                .iter()
                                .find(|relationship| relationship.id == self.id)
                                .map(|relationship| relationship.status.clone().into())
                                .unwrap_or_default()
                        })
                        .unwrap_or_default(),
                    calculate_user_permissions(&mut query)
                        .await
                        .has_user_permission(UserPermission::ViewProfile),
                )
            }
        } else {
            (RelationshipStatus::None, false)
        };

        let badges = self.get_badges().await;
        let (awards, look) = (self.awards().await, self.active_look().await);
        let tag = self.active_tag();

        User {
            username: self.username,
            discriminator: self.discriminator,
            display_name: self.display_name,
            pronouns: self.pronouns,
            avatar: self.avatar.map(|file| file.into()),
            relations: if let Some(crate::User { id, .. }) = perspective {
                if id == &self.id {
                    self.relations
                        .unwrap_or_default()
                        .into_iter()
                        .map(|relation| relation.into())
                        .collect()
                } else {
                    vec![]
                }
            } else {
                vec![]
            },
            badges,
            online: can_see_profile
                && murphy_presence::is_online(&self.id).await
                && !matches!(
                    self.status,
                    Some(crate::UserStatus {
                        presence: Some(crate::Presence::Invisible),
                        ..
                    })
                ),
            status: if can_see_profile {
                self.status.and_then(|status| status.into(true))
            } else {
                None
            },
            flags: self.flags.unwrap_or_default() as u32,
            privileged: self.privileged,
            bot: self.bot.map(|bot| bot.into()),
            awards,
            look,
            tag,
            privacy: None,
            relationship,
            id: self.id,
        }
    }

    /// Convert user object into user model assuming mutual connection
    ///
    /// Relations will never be included, i.e. when we process ourselves
    pub async fn into_known<'a, P>(self, perspective: P, is_online: bool) -> User
    where
        P: Into<Option<&'a crate::User>>,
    {
        let perspective = perspective.into();
        let (relationship, can_see_profile) = if let Some(perspective) = perspective {
            if perspective.id == self.id {
                (RelationshipStatus::User, true)
            } else {
                let relationship = perspective
                    .relations
                    .as_ref()
                    .map(|relations| {
                        relations
                            .iter()
                            .find(|relationship| relationship.id == self.id)
                            .map(|relationship| relationship.status.clone().into())
                            .unwrap_or_default()
                    })
                    .unwrap_or_default();

                let can_see_profile = relationship != RelationshipStatus::BlockedOther;
                (relationship, can_see_profile)
            }
        } else {
            (RelationshipStatus::None, false)
        };

        let badges = self.get_badges().await;
        let (awards, look) = (self.awards().await, self.active_look().await);
        let tag = self.active_tag();

        User {
            username: self.username,
            discriminator: self.discriminator,
            display_name: self.display_name,
            pronouns: self.pronouns,
            avatar: self.avatar.map(|file| file.into()),
            relations: vec![],
            badges,
            online: can_see_profile
                && is_online
                && !matches!(
                    self.status,
                    Some(crate::UserStatus {
                        presence: Some(crate::Presence::Invisible),
                        ..
                    })
                ),
            status: if can_see_profile {
                self.status.and_then(|status| status.into(true))
            } else {
                None
            },
            flags: self.flags.unwrap_or_default() as u32,
            privileged: self.privileged,
            bot: self.bot.map(|bot| bot.into()),
            awards,
            look,
            tag,
            privacy: None,
            relationship,
            id: self.id,
        }
    }

    /// Convert user object into user model without presence information
    pub async fn into_known_static(self, is_online: bool) -> User {
        let badges = self.get_badges().await;
        let (awards, look) = (self.awards().await, self.active_look().await);
        let tag = self.active_tag();

        User {
            username: self.username,
            discriminator: self.discriminator,
            display_name: self.display_name,
            pronouns: self.pronouns,
            avatar: self.avatar.map(|file| file.into()),
            relations: vec![],
            badges,
            online: is_online
                && !matches!(
                    self.status,
                    Some(crate::UserStatus {
                        presence: Some(crate::Presence::Invisible),
                        ..
                    })
                ),
            status: self.status.and_then(|status| status.into(true)),
            flags: self.flags.unwrap_or_default() as u32,
            privileged: self.privileged,
            bot: self.bot.map(|bot| bot.into()),
            awards,
            look,
            tag,
            privacy: None,
            relationship: RelationshipStatus::None, // events client will populate this from cache
            id: self.id,
        }
    }

    pub async fn into_self(self, force_online: bool) -> User {
        let badges = self.get_badges().await;
        let (awards, look) = (self.awards().await, self.active_look().await);
        let tag = self.active_tag();

        User {
            username: self.username,
            discriminator: self.discriminator,
            display_name: self.display_name,
            pronouns: self.pronouns,
            avatar: self.avatar.map(|file| file.into()),
            relations: self
                .relations
                .map(|relationships| {
                    relationships
                        .into_iter()
                        .map(|relationship| relationship.into())
                        .collect()
                })
                .unwrap_or_default(),
            badges,
            online: (force_online || murphy_presence::is_online(&self.id).await)
                && !matches!(
                    self.status,
                    Some(crate::UserStatus {
                        presence: Some(crate::Presence::Invisible),
                        ..
                    })
                ),
            status: self.status.and_then(|status| status.into(true)),
            flags: self.flags.unwrap_or_default() as u32,
            privileged: self.privileged,
            bot: self.bot.map(|bot| bot.into()),
            awards,
            look,
            tag,
            privacy: Some(self.privacy.unwrap_or_default().into()),
            relationship: RelationshipStatus::User,
            id: self.id,
        }
    }

    pub fn as_author_for_system(&self) -> MessageAuthor {
        MessageAuthor::System {
            username: &self.username,
            avatar: self.avatar.as_ref().map(|file| file.id.as_ref()),
        }
    }
}

impl From<User> for crate::User {
    fn from(value: User) -> crate::User {
        crate::User {
            id: value.id,
            username: value.username,
            discriminator: value.discriminator,
            display_name: value.display_name,
            pronouns: value.pronouns,
            avatar: value.avatar.map(Into::into),
            relations: None,
            badges: Some(value.badges as i32),
            status: value.status.map(Into::into),
            profile: None,
            flags: Some(value.flags as i32),
            privileged: value.privileged,
            bot: value.bot.map(Into::into),
            ratelimit_overrides: None,
            suspended_until: None,
            last_acknowledged_policy_change: Timestamp::UNIX_EPOCH,
            entitlements: None,
            stats: None,
            look: value.look.map(Into::into),
            tag: None,
            privacy: None,
        }
    }
}

impl From<crate::PartialUser> for PartialUser {
    fn from(value: crate::PartialUser) -> Self {
        PartialUser {
            username: value.username,
            discriminator: value.discriminator,
            display_name: value.display_name,
            pronouns: value.pronouns,
            avatar: value.avatar.map(|file| file.into()),
            relations: value.relations.map(|relationships| {
                relationships
                    .into_iter()
                    .map(|relationship| relationship.into())
                    .collect()
            }),
            badges: value.badges.map(|badges| badges as u32),
            status: value.status.and_then(|status| status.into(false)),
            flags: value.flags.map(|flags| flags as u32),
            privileged: value.privileged,
            bot: value.bot.map(|bot| bot.into()),
            awards: None,
            look: value.look.map(Into::into),
            tag: value.tag.map(Into::into),
            // everybody gets to see these events
            privacy: None,
            relationship: None,
            online: None,
            id: value.id,
        }
    }
}

impl From<FieldsUser> for crate::FieldsUser {
    fn from(value: FieldsUser) -> Self {
        match value {
            FieldsUser::Avatar => crate::FieldsUser::Avatar,
            FieldsUser::ProfileBackground => crate::FieldsUser::ProfileBackground,
            FieldsUser::ProfileContent => crate::FieldsUser::ProfileContent,
            FieldsUser::StatusPresence => crate::FieldsUser::StatusPresence,
            FieldsUser::StatusText => crate::FieldsUser::StatusText,
            FieldsUser::DisplayName => crate::FieldsUser::DisplayName,
            FieldsUser::Pronouns => crate::FieldsUser::Pronouns,
            FieldsUser::Look => crate::FieldsUser::Look,
            FieldsUser::Tag => crate::FieldsUser::Tag,

            FieldsUser::Internal => crate::FieldsUser::None,
        }
    }
}

impl From<crate::FieldsUser> for FieldsUser {
    fn from(value: crate::FieldsUser) -> Self {
        match value {
            crate::FieldsUser::Avatar => FieldsUser::Avatar,
            crate::FieldsUser::ProfileBackground => FieldsUser::ProfileBackground,
            crate::FieldsUser::ProfileContent => FieldsUser::ProfileContent,
            crate::FieldsUser::StatusPresence => FieldsUser::StatusPresence,
            crate::FieldsUser::StatusText => FieldsUser::StatusText,
            crate::FieldsUser::DisplayName => FieldsUser::DisplayName,
            crate::FieldsUser::Pronouns => FieldsUser::Pronouns,
            crate::FieldsUser::Look => FieldsUser::Look,
            crate::FieldsUser::Tag => FieldsUser::Tag,

            crate::FieldsUser::Suspension => FieldsUser::Internal,
            crate::FieldsUser::None => FieldsUser::Internal,
        }
    }
}

impl From<crate::RelationshipStatus> for RelationshipStatus {
    fn from(value: crate::RelationshipStatus) -> Self {
        match value {
            crate::RelationshipStatus::None => RelationshipStatus::None,
            crate::RelationshipStatus::User => RelationshipStatus::User,
            crate::RelationshipStatus::Friend => RelationshipStatus::Friend,
            crate::RelationshipStatus::Outgoing => RelationshipStatus::Outgoing,
            crate::RelationshipStatus::Incoming => RelationshipStatus::Incoming,
            crate::RelationshipStatus::Blocked => RelationshipStatus::Blocked,
            crate::RelationshipStatus::BlockedOther => RelationshipStatus::BlockedOther,
        }
    }
}

impl From<crate::Relationship> for Relationship {
    fn from(value: crate::Relationship) -> Self {
        Self {
            user_id: value.id,
            status: value.status.into(),
        }
    }
}

impl From<crate::Entitlement> for Entitlement {
    fn from(value: crate::Entitlement) -> Self {
        Self {
            key: value.key,
            expires_at: value.expires_at,
            revision: value.revision,
            source: value.source,
            since: value.since,
        }
    }
}

impl From<crate::Presence> for Presence {
    fn from(value: crate::Presence) -> Self {
        match value {
            crate::Presence::Online => Presence::Online,
            crate::Presence::Idle => Presence::Idle,
            crate::Presence::Focus => Presence::Focus,
            crate::Presence::Busy => Presence::Busy,
            crate::Presence::Invisible => Presence::Invisible,
        }
    }
}

impl From<Presence> for crate::Presence {
    fn from(value: Presence) -> crate::Presence {
        match value {
            Presence::Online => crate::Presence::Online,
            Presence::Idle => crate::Presence::Idle,
            Presence::Focus => crate::Presence::Focus,
            Presence::Busy => crate::Presence::Busy,
            Presence::Invisible => crate::Presence::Invisible,
        }
    }
}

impl crate::UserStatus {
    fn into(self, discard_invisible: bool) -> Option<UserStatus> {
        let status = UserStatus {
            text: self.text,
            presence: self.presence.and_then(|presence| {
                if discard_invisible && presence == crate::Presence::Invisible {
                    None
                } else {
                    Some(presence.into())
                }
            }),
        };

        if status.text.is_none() && status.presence.is_none() {
            None
        } else {
            Some(status)
        }
    }
}

impl From<UserStatus> for crate::UserStatus {
    fn from(value: UserStatus) -> crate::UserStatus {
        crate::UserStatus {
            text: value.text,
            presence: value.presence.map(|presence| presence.into()),
        }
    }
}

impl From<crate::UserProfile> for UserProfile {
    fn from(value: crate::UserProfile) -> Self {
        UserProfile {
            content: value.content,
            background: value.background.map(|file| file.into()),
        }
    }
}

impl From<UserProfile> for crate::UserProfile {
    fn from(value: UserProfile) -> crate::UserProfile {
        crate::UserProfile {
            content: value.content,
            background: value.background.map(|file| file.into()),
        }
    }
}
