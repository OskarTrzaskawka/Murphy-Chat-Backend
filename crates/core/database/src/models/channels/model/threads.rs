use super::*;

/// Most threads that a server can have at once
pub const MAX_THREADS: usize = 1000;

#[allow(clippy::disallowed_methods)]
/// Threads are channels that belong to another channel. They carry a copy of
/// its permissions, so everything that checks those works for them as well.
impl Channel {
    /// Start a thread in this channel
    pub async fn create_thread(
        &self,
        db: &Database,
        author: &str,
        name: String,
        message: Option<String>,
    ) -> Result<Channel> {
        let Channel::TextChannel {
            id: parent,
            server,
            default_permissions,
            role_permissions,
            nsfw,
            slowmode,
            thread: None,
            ..
        } = self
        else {
            return Err(create_error!(InvalidOperation));
        };

        if db.count_threads(server).await? >= MAX_THREADS {
            return Err(create_error!(TooManyChannels { max: MAX_THREADS }));
        }

        let id = Ulid::new().to_string();
        let channel = Channel::TextChannel {
            id: id.clone(),
            server: server.clone(),
            name,
            description: None,
            icon: None,
            last_message_id: None,
            default_permissions: *default_permissions,
            role_permissions: role_permissions.clone(),
            nsfw: *nsfw,
            voice: None,
            slowmode: *slowmode,
            forum: false,
            thread: Some(v0::Thread {
                channel: parent.clone(),
                message,
                author: author.to_string(),
                closed_by: None,
            }),
        };

        db.insert_channel(&channel).await?;
        // others may start one at the same time, so the list isn't replaced
        db.add_channel_to_server(server, &id).await?;
        let channels = db.fetch_server(server).await?.channels;

        EventV1::ServerUpdate {
            id: server.clone(),
            data: PartialServer {
                channels: Some(channels),
                ..Default::default()
            }
            .into(),
            clear: vec![],
        }
        .p(server.clone())
        .await;
        EventV1::ChannelCreate(channel.clone().into())
            .p(server.clone())
            .await;

        Ok(channel)
    }

    /// Give the threads of this channel the permissions that it has now
    pub(super) async fn sync_threads(&self, db: &Database) -> Result<()> {
        let Channel::TextChannel {
            id,
            server,
            default_permissions,
            role_permissions,
            nsfw,
            thread: None,
            ..
        } = self
        else {
            return Ok(());
        };

        for thread in db.fetch_threads(id).await? {
            let partial = PartialChannel {
                default_permissions: *default_permissions,
                role_permissions: Some(role_permissions.clone()),
                nsfw: Some(*nsfw),
                ..Default::default()
            };
            let remove = if default_permissions.is_none() {
                vec![FieldsChannel::DefaultPermissions]
            } else {
                vec![]
            };

            db.update_channel(thread.id(), &partial, remove.clone())
                .await?;
            EventV1::ChannelUpdate {
                id: thread.id().to_string(),
                data: partial.into(),
                clear: remove.into_iter().map(|field| field.into()).collect(),
            }
            .p(server.clone())
            .await;
        }

        Ok(())
    }
}
