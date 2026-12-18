use super::*;

#[allow(clippy::disallowed_methods)]
/// Changing channels
impl Channel {
    /// Set role permission on a channel
    pub async fn set_role_permission(
        &mut self,
        db: &Database,
        role_id: &str,
        permissions: OverrideField,
    ) -> Result<()> {
        match self {
            Channel::TextChannel {
                id,
                server,
                role_permissions,
                ..
            } => {
                db.set_channel_role_permission(id, role_id, permissions)
                    .await?;

                role_permissions.insert(role_id.to_string(), permissions);

                EventV1::ChannelUpdate {
                    id: id.clone(),
                    data: PartialChannel {
                        role_permissions: Some(role_permissions.clone()),
                        ..Default::default()
                    }
                    .into(),
                    clear: vec![],
                }
                .p(server.clone())
                .await;

                self.sync_threads(db).await
            }
            _ => Err(create_error!(InvalidOperation)),
        }
    }

    /// Update channel data
    pub async fn update(
        &mut self,
        db: &Database,
        partial: PartialChannel,
        remove: Vec<FieldsChannel>,
    ) -> Result<()> {
        for field in &remove {
            self.remove_field(field);
        }

        let inherited = partial.role_permissions.is_some()
            || partial.default_permissions.is_some()
            || partial.nsfw.is_some()
            || remove.contains(&FieldsChannel::DefaultPermissions);

        self.apply_options(partial.clone());

        let id = self.id().to_string();
        db.update_channel(&id, &partial, remove.clone()).await?;
        let bcast = match self {
            Channel::TextChannel { server, .. } => server.clone(),
            _ => id.clone(),
        };

        EventV1::ChannelUpdate {
            id: id.clone(),
            data: partial.into(),
            clear: remove.into_iter().map(|v| v.into()).collect(),
        }
        .p(bcast)
        .await;

        if inherited {
            self.sync_threads(db).await?;
        }

        Ok(())
    }

    /// Remove a field from Channel object
    pub fn remove_field(&mut self, field: &FieldsChannel) {
        match field {
            FieldsChannel::Description => match self {
                Self::Group { description, .. } | Self::TextChannel { description, .. } => {
                    description.take();
                }
                _ => {}
            },
            FieldsChannel::Icon => match self {
                Self::Group { icon, .. } | Self::TextChannel { icon, .. } => {
                    icon.take();
                }
                _ => {}
            },
            FieldsChannel::DefaultPermissions => match self {
                Self::TextChannel {
                    default_permissions,
                    ..
                } => {
                    default_permissions.take();
                }
                _ => {}
            },
            FieldsChannel::Voice => match self {
                Self::TextChannel { voice, .. } => {
                    voice.take();
                }
                _ => {}
            },
            FieldsChannel::Slowmode => match self {
                Self::TextChannel { slowmode, .. } => {
                    slowmode.take();
                }
                _ => {}
            },
        }
    }

    /// Remove multiple fields from Channel object
    pub fn remove_fields(&mut self, partial: Vec<FieldsChannel>) {
        for field in partial {
            self.remove_field(&field)
        }
    }

    /// Apply partial channel to channel
    #[allow(deprecated)]
    pub fn apply_options(&mut self, partial: PartialChannel) {
        match self {
            Self::SavedMessages { .. } => {}
            Self::DirectMessage { active, .. } => {
                if let Some(v) = partial.active {
                    *active = v;
                }
            }
            Self::Group {
                name,
                owner,
                description,
                icon,
                nsfw,
                permissions,
                ..
            } => {
                if let Some(v) = partial.name {
                    *name = v;
                }

                if let Some(v) = partial.owner {
                    *owner = v;
                }

                if let Some(v) = partial.description {
                    description.replace(v);
                }

                if let Some(v) = partial.icon {
                    icon.replace(v);
                }

                if let Some(v) = partial.nsfw {
                    *nsfw = v;
                }

                if let Some(v) = partial.permissions {
                    permissions.replace(v);
                }
            }
            Self::TextChannel {
                name,
                description,
                icon,
                nsfw,
                default_permissions,
                role_permissions,
                voice,
                thread,
                ..
            } => {
                if let Some(v) = partial.name {
                    *name = v;
                }

                if let Some(v) = partial.description {
                    description.replace(v);
                }

                if let Some(v) = partial.icon {
                    icon.replace(v);
                }

                if let Some(v) = partial.nsfw {
                    *nsfw = v;
                }

                if let Some(v) = partial.role_permissions {
                    *role_permissions = v;
                }

                if let Some(v) = partial.default_permissions {
                    default_permissions.replace(v);
                }

                if let Some(v) = partial.voice {
                    voice.replace(v);
                }

                if let Some(v) = partial.thread {
                    thread.replace(v);
                }
            }
        }
    }

    /// Generates a PartialChannel containing the data which has changed in an update
    pub fn generate_diff(
        &self,
        partial: &PartialChannel,
        remove: &[FieldsChannel],
    ) -> PartialChannel {
        let mut before = PartialChannel::default();

        match self {
            Channel::SavedMessages { .. } => {}
            Channel::DirectMessage {
                active,
                last_message_id,
                ..
            } => {
                if partial.active.is_some() {
                    before.active = Some(*active);
                };

                if partial.last_message_id.is_some() {
                    before.last_message_id = last_message_id.clone()
                };
            }
            Channel::Group {
                name,
                owner,
                description,
                icon,
                last_message_id,
                permissions,
                nsfw,
                ..
            } => {
                if partial.name.is_some() {
                    before.name = Some(name.clone());
                };

                if partial.owner.is_some() {
                    before.owner = Some(owner.clone());
                };

                if partial.description.is_some() || remove.contains(&FieldsChannel::Description) {
                    before.description = description.clone();
                };

                if partial.icon.is_some() || remove.contains(&FieldsChannel::Icon) {
                    before.icon = icon.clone();
                };

                if partial.last_message_id.is_some() {
                    before.last_message_id = last_message_id.clone()
                };

                if partial.permissions.is_some() {
                    before.permissions = *permissions;
                };

                if partial.nsfw.is_some() {
                    before.nsfw = Some(*nsfw);
                };
            }
            Channel::TextChannel {
                name,
                description,
                icon,
                last_message_id,
                default_permissions,
                role_permissions,
                nsfw,
                voice,
                slowmode,
                thread,
                ..
            } => {
                if partial.name.is_some() {
                    before.name = Some(name.clone());
                };

                if partial.description.is_some() || remove.contains(&FieldsChannel::Description) {
                    before.description = description.clone();
                };

                if partial.icon.is_some() || remove.contains(&FieldsChannel::Icon) {
                    before.icon = icon.clone();
                };

                if partial.last_message_id.is_some() {
                    before.last_message_id = last_message_id.clone()
                };

                if partial.default_permissions.is_some()
                    || remove.contains(&FieldsChannel::DefaultPermissions)
                {
                    before.default_permissions = *default_permissions;
                };

                if partial.role_permissions.is_some() {
                    before.role_permissions = Some(role_permissions.clone());
                };

                if partial.nsfw.is_some() {
                    before.nsfw = Some(*nsfw);
                };

                if partial.voice.is_some() || remove.contains(&FieldsChannel::Voice) {
                    before.voice = voice.clone();
                };

                if partial.slowmode.is_some() {
                    before.slowmode = *slowmode;
                }

                if partial.thread.is_some() {
                    before.thread = thread.clone();
                }
            }
        }

        before
    }
}
