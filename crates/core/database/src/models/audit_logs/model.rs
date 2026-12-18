use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

use iso8601_timestamp::Timestamp;
use murphy_config::config;
use ulid::Ulid;

use crate::util::permissions::DatabasePermissionQuery;
use crate::{Database, Message, Server, PartialChannel, PartialMember, PartialRole, PartialServer, User, PartialEmoji};
use murphy_models::v0;
use murphy_permissions::{calculate_channel_permissions, ChannelPermission, OverrideField};
use murphy_result::Result;

auto_derived!(
    /// Audit log entry
    pub struct AuditLogEntry {
        /// Unique ID
        #[serde(rename = "_id")]
        pub id: String,

        /// When the audit log entry gets auto-deleted
        ///
        /// This is only stored in the database and not given to users.
        pub expires_at: Timestamp,

        /// The server the entry happened in
        pub server: String,
        /// User provided reason
        pub reason: Option<String>,
        /// User who ran the action
        pub user: String,
        /// User this action is targetting
        pub target: Option<String>,
        /// The action ran
        pub action: AuditLogEntryAction,
    }

    /// Indivual audit log action
    #[serde(tag = "type")]
    #[allow(clippy::large_enum_variant)]
    pub enum AuditLogEntryAction {
        MessageDelete {
            author: String,
            channel: String,
            /// Missing when it had no text, or when whoever asks may not read the channel
            #[serde(skip_serializing_if = "Option::is_none", default)]
            content: Option<String>,
            /// How many files it had
            #[serde(default)]
            files: usize,
        },
        /// Somebody changed what they had written
        MessageEdit {
            message: String,
            author: String,
            channel: String,
            #[serde(skip_serializing_if = "Option::is_none", default)]
            before: Option<String>,
            #[serde(skip_serializing_if = "Option::is_none", default)]
            after: Option<String>,
        },
        /// Something was kept out automatically
        Automod {
            rule: v0::AutomodRule,
            #[serde(skip_serializing_if = "Option::is_none", default)]
            channel: Option<String>,
            /// What they tried to write
            #[serde(skip_serializing_if = "Option::is_none", default)]
            content: Option<String>,
        },
        MessageBulkDelete {
            channel: String,
            count: usize,
            #[serde(default)]
            messages: Vec<LoggedMessage>,
        },
        MessagePin {
            message: String,
            author: String,
            channel: String,
        },
        MessageUnpin {
            message: String,
            author: String,
            channel: String,
        },
        BanCreate {
            user: String,
        },
        BanDelete {
            user: String,
        },
        ChannelCreate {
            channel: String,
            name: String,
        },
        ChannelEdit {
            channel: String,
            before: PartialChannel,
            after: PartialChannel,
        },
        ChannelRolePermissionsEdit {
            channel: String,
            role: String,
            permissions: OverrideField,
        },
        ChannelDelete {
            channel: String,
            name: String,
        },
        MemberEdit {
            user: String,
            before: PartialMember,
            after: PartialMember,
        },
        MemberKick {
            user: String,
        },
        ServerEdit {
            before: PartialServer,
            after: PartialServer,
        },
        RoleEdit {
            role: String,
            before: PartialRole,
            after: PartialRole,
        },
        RoleCreate {
            role: String,
            name: String,
        },
        RoleDelete {
            role: String,
            name: String,
        },
        RolesReorder {
            before: Vec<String>,
            after: Vec<String>,
        },
        InviteCreate {
            invite: String,
            channel: String,
        },
        InviteDelete {
            invite: String,
            channel: String,
        },
        WebhookCreate {
            webhook: String,
            name: String,
            channel: String,
        },
        WebhookDelete {
            webhook: String,
            name: String,
            channel: String,
        },
        EmojiCreate {
            emoji: String,
            name: String,
        },
        EmojiUpdate {
            emoji: String,
            before: PartialEmoji,
            after: PartialEmoji,
        },
        EmojiDelete {
            emoji: String,
            name: String,
        },
    }

    /// Message that was deleted together with others
    pub struct LoggedMessage {
        pub author: String,
        #[serde(skip_serializing_if = "Option::is_none", default)]
        pub content: Option<String>,
        #[serde(default)]
        pub files: usize,
    }

    /// Audit Log Query
    pub struct AuditLogQuery {
        /// Filter by who ran the action
        pub user: Option<String>,
        /// Filter by who the action is targetting
        pub target: Option<String>,
        /// Filter by the action type
        pub r#type: Option<Vec<String>>,
        /// Entries before a certain entry id
        pub before: Option<String>,
        /// Entries after a certain entry id
        pub after: Option<String>,
        /// Maximum number of entries to fetch
        pub limit: i64,
    }
);

impl AuditLogEntryAction {
    // TODO: migrate this to a rabbitmq queue to avoid spawning lots of tasks
    /// Generates an `AuditLogEntry` for the current action and inserts it into the database
    pub async fn insert<R: Into<Option<String>>>(
        self,
        db: &Database,
        server: String,
        reason: R,
        user: String,
        target: Option<String>,
    ) -> AuditLogEntry {
        let config = config().await;

        let id = Ulid::new();
        let expires_at = id
            .datetime()
            .checked_add(Duration::from_secs(config.api.audit_logs.expires_after))
            .unwrap()
            .into();

        let entry = AuditLogEntry {
            id: id.to_string(),
            expires_at,
            server,
            reason: reason.into(),
            user,
            target,
            action: self,
        };

        // running the insert inside a task can cause race conditions in the test so for now just dont use a task for tests for now
        // this will need to be redone for when we migrate to using rabbitmq here anyway.
        #[cfg(not(test))]
        tokio::task::spawn({
            let db = db.clone();
            let entry = entry.clone();

            async move { murphy_config::report_internal_error!(db.insert_audit_log_entry(&entry).await) }
        });

        #[cfg(test)]
        db.insert_audit_log_entry(&entry).await.unwrap();

        entry
    }
}

impl From<&Message> for LoggedMessage {
    fn from(message: &Message) -> Self {
        LoggedMessage {
            author: message.author.clone(),
            content: message.content.clone().filter(|text| !text.is_empty()),
            files: message.attachments.as_ref().map(Vec::len).unwrap_or_default(),
        }
    }
}

impl AuditLogEntry {
    /// Channel and text of the messages that this entry is about
    pub fn written(&mut self) -> Option<(&str, Vec<&mut Option<String>>)> {
        match &mut self.action {
            AuditLogEntryAction::MessageDelete {
                channel, content, ..
            } => Some((channel, vec![content])),
            AuditLogEntryAction::MessageEdit {
                channel,
                before,
                after,
                ..
            } => Some((channel, vec![before, after])),
            AuditLogEntryAction::MessageBulkDelete {
                channel, messages, ..
            } => Some((
                channel,
                messages
                    .iter_mut()
                    .map(|message| &mut message.content)
                    .collect(),
            )),
            AuditLogEntryAction::Automod {
                channel: Some(channel),
                content,
                ..
            } => Some((channel, vec![content])),
            _ => None,
        }
    }

    /// Take out what was written in channels that this person can't read
    ///
    /// Whoever may see the log can see who deleted something there, but not
    /// what it said. Once a channel is gone only the owner can.
    pub async fn hide_unreadable(
        db: &Database,
        server: &Server,
        user: &User,
        entries: &mut [Self],
    ) -> Result<()> {
        let mut readable: HashMap<String, bool> = HashMap::new();

        for entry in entries {
            let Some((channel, texts)) = entry.written() else {
                continue;
            };

            let may_read = match readable.get(channel) {
                Some(may_read) => *may_read,
                None => {
                    let may_read = match db.fetch_channel(channel).await {
                        Ok(channel) => {
                            let mut query = DatabasePermissionQuery::new(db, user)
                                .server(server)
                                .channel(&channel);
                            let permissions = calculate_channel_permissions(&mut query).await;
                            permissions.has_channel_permission(ChannelPermission::ViewChannel)
                                && permissions
                                    .has_channel_permission(ChannelPermission::ReadMessageHistory)
                        }
                        Err(_) => server.owner == user.id,
                    };
                    readable.insert(channel.to_string(), may_read);
                    may_read
                }
            };

            if !may_read {
                for text in texts {
                    *text = None;
                }
            }
        }

        Ok(())
    }

    /// Fetches the corrasponding users and members for each audit log entry
    pub async fn with_users(
        db: &Database,
        server_id: &str,
        user: &User,
        entries: &[Self],
    ) -> Result<(Vec<v0::User>, Vec<v0::Member>)> {
        let mut user_ids = HashSet::new();

        for entry in entries {
            user_ids.insert(entry.user.clone());

            match &entry.action {
                AuditLogEntryAction::MessageDelete { author, .. } => {
                    user_ids.insert(author.clone());
                }
                AuditLogEntryAction::MessageEdit { author, .. } => {
                    user_ids.insert(author.clone());
                }
                AuditLogEntryAction::Automod { .. } => {}
                AuditLogEntryAction::BanCreate { user } => {
                    user_ids.insert(user.clone());
                }
                AuditLogEntryAction::BanDelete { user } => {
                    user_ids.insert(user.clone());
                }
                AuditLogEntryAction::ChannelCreate { .. } => {}
                AuditLogEntryAction::MemberEdit { user, .. } => {
                    user_ids.insert(user.clone());
                }
                AuditLogEntryAction::MemberKick { user } => {
                    user_ids.insert(user.clone());
                }
                AuditLogEntryAction::MessagePin { author, .. } => {
                    user_ids.insert(author.clone());
                }
                AuditLogEntryAction::MessageUnpin { author, .. } => {
                    user_ids.insert(author.clone());
                }
                AuditLogEntryAction::ServerEdit { .. } => {}
                AuditLogEntryAction::RoleEdit { .. } => {}
                AuditLogEntryAction::RoleCreate { .. } => {}
                AuditLogEntryAction::RoleDelete { .. } => {}
                AuditLogEntryAction::RolesReorder { .. } => {}
                AuditLogEntryAction::MessageBulkDelete { messages, .. } => {
                    user_ids.extend(messages.iter().map(|message| message.author.clone()));
                }
                AuditLogEntryAction::ChannelEdit { .. } => {}
                AuditLogEntryAction::ChannelRolePermissionsEdit { .. } => {}
                AuditLogEntryAction::ChannelDelete { .. } => {}
                AuditLogEntryAction::InviteCreate { .. } => {}
                AuditLogEntryAction::InviteDelete { .. } => {}
                AuditLogEntryAction::WebhookCreate { .. } => {}
                AuditLogEntryAction::WebhookDelete { .. } => {}
                AuditLogEntryAction::EmojiCreate { .. } => {}
                AuditLogEntryAction::EmojiUpdate { .. } => {}
                AuditLogEntryAction::EmojiDelete { .. } => {}
            };
        }

        let user_ids = user_ids.into_iter().collect::<Vec<_>>();

        let users = User::fetch_many_ids_as_mutuals(db, user, &user_ids).await?;
        let members = db
            .fetch_members(server_id, &user_ids)
            .await?
            .into_iter()
            .map(Into::into)
            .collect();

        Ok((users, members))
    }
}
