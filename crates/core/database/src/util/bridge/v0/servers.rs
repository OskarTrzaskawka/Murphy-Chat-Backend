use super::*;

impl From<crate::ServerBan> for ServerBan {
    fn from(value: crate::ServerBan) -> Self {
        ServerBan {
            id: value.id.into(),
            reason: value.reason,
        }
    }
}

impl From<crate::Member> for Member {
    fn from(value: crate::Member) -> Self {
        Member {
            id: value.id.into(),
            joined_at: value.joined_at,
            nickname: value.nickname,
            pronouns: value.pronouns,
            avatar: value.avatar.map(|f| f.into()),
            roles: value.roles,
            timeout: value.timeout,
            can_publish: value.can_publish,
            can_receive: value.can_receive,
        }
    }
}

impl From<Member> for crate::Member {
    fn from(value: Member) -> crate::Member {
        crate::Member {
            id: value.id.into(),
            joined_at: value.joined_at,
            nickname: value.nickname,
            pronouns: value.pronouns,
            avatar: value.avatar.map(|f| f.into()),
            roles: value.roles,
            timeout: value.timeout,
            can_publish: value.can_publish,
            can_receive: value.can_receive,
        }
    }
}

impl From<crate::PartialMember> for PartialMember {
    fn from(value: crate::PartialMember) -> Self {
        PartialMember {
            id: value.id.map(|id| id.into()),
            joined_at: value.joined_at,
            nickname: value.nickname,
            pronouns: value.pronouns,
            avatar: value.avatar.map(|f| f.into()),
            roles: value.roles,
            timeout: value.timeout,
            can_publish: value.can_publish,
            can_receive: value.can_receive,
        }
    }
}

impl From<PartialMember> for crate::PartialMember {
    fn from(value: PartialMember) -> crate::PartialMember {
        crate::PartialMember {
            id: value.id.map(|id| id.into()),
            joined_at: value.joined_at,
            nickname: value.nickname,
            pronouns: value.pronouns,
            avatar: value.avatar.map(|f| f.into()),
            roles: value.roles,
            timeout: value.timeout,
            can_publish: value.can_publish,
            can_receive: value.can_receive,
        }
    }
}

impl From<crate::MemberCompositeKey> for MemberCompositeKey {
    fn from(value: crate::MemberCompositeKey) -> Self {
        MemberCompositeKey {
            server: value.server,
            user: value.user,
        }
    }
}

impl From<MemberCompositeKey> for crate::MemberCompositeKey {
    fn from(value: MemberCompositeKey) -> crate::MemberCompositeKey {
        crate::MemberCompositeKey {
            server: value.server,
            user: value.user,
        }
    }
}

impl From<crate::FieldsMember> for FieldsMember {
    fn from(value: crate::FieldsMember) -> Self {
        match value {
            crate::FieldsMember::Avatar => FieldsMember::Avatar,
            crate::FieldsMember::Nickname => FieldsMember::Nickname,
            crate::FieldsMember::Pronouns => FieldsMember::Pronouns,
            crate::FieldsMember::Roles => FieldsMember::Roles,
            crate::FieldsMember::Timeout => FieldsMember::Timeout,
            crate::FieldsMember::CanReceive => FieldsMember::CanReceive,
            crate::FieldsMember::CanPublish => FieldsMember::CanPublish,
            crate::FieldsMember::JoinedAt => FieldsMember::JoinedAt,
            crate::FieldsMember::VoiceChannel => FieldsMember::VoiceChannel,
        }
    }
}

impl From<FieldsMember> for crate::FieldsMember {
    fn from(value: FieldsMember) -> crate::FieldsMember {
        match value {
            FieldsMember::Avatar => crate::FieldsMember::Avatar,
            FieldsMember::Nickname => crate::FieldsMember::Nickname,
            FieldsMember::Pronouns => crate::FieldsMember::Pronouns,
            FieldsMember::Roles => crate::FieldsMember::Roles,
            FieldsMember::Timeout => crate::FieldsMember::Timeout,
            FieldsMember::CanReceive => crate::FieldsMember::CanReceive,
            FieldsMember::CanPublish => crate::FieldsMember::CanPublish,
            FieldsMember::JoinedAt => crate::FieldsMember::JoinedAt,
            FieldsMember::VoiceChannel => crate::FieldsMember::VoiceChannel,
        }
    }
}

impl From<crate::RemovalIntention> for RemovalIntention {
    fn from(value: crate::RemovalIntention) -> Self {
        match value {
            crate::RemovalIntention::Ban => RemovalIntention::Ban,
            crate::RemovalIntention::Kick => RemovalIntention::Kick,
            crate::RemovalIntention::Leave => RemovalIntention::Leave,
        }
    }
}

impl crate::Server {
    pub async fn into(self, db: &Database) -> Server {
        let approximate_member_count = self.get_approximate_member_count(db).await;

        Server {
            id: self.id,
            owner: self.owner,
            name: self.name,
            description: self.description,
            channels: self.channels,
            categories: self
                .categories
                .map(|categories| categories.into_iter().map(|v| v.into()).collect()),
            system_messages: self.system_messages.map(|v| v.into()),
            roles: self.roles.into_iter().map(|(k, v)| (k, v.into())).collect(),
            default_permissions: self.default_permissions,
            icon: self.icon.map(|f| f.into()),
            banner: self.banner.map(|f| f.into()),
            flags: self.flags.unwrap_or_default() as u32,
            nsfw: self.nsfw,
            analytics: self.analytics,
            discoverable: self.discoverable,
            premium_until: self.premium_until,
            address: self.address,
            listing: self.listing,
            tag: self.tag,
            welcome: self.welcome,
            sounds: self.sounds,
            approximate_member_count,
        }
    }
}

impl From<Server> for crate::Server {
    fn from(value: Server) -> crate::Server {
        crate::Server {
            id: value.id,
            owner: value.owner,
            name: value.name,
            description: value.description,
            channels: value.channels,
            categories: value
                .categories
                .map(|categories| categories.into_iter().map(|v| v.into()).collect()),
            system_messages: value.system_messages.map(|v| v.into()),
            roles: value
                .roles
                .into_iter()
                .map(|(k, v)| (k, v.into()))
                .collect(),
            default_permissions: value.default_permissions,
            icon: value.icon.map(|f| f.into()),
            banner: value.banner.map(|f| f.into()),
            flags: Some(value.flags as i32),
            nsfw: value.nsfw,
            analytics: value.analytics,
            discoverable: value.discoverable,
            premium_until: value.premium_until,
            address: value.address,
            listing: value.listing,
            tag: value.tag,
            welcome: value.welcome,
            sounds: value.sounds,
            automod: None,
        }
    }
}

impl From<crate::PartialServer> for PartialServer {
    fn from(value: crate::PartialServer) -> Self {
        PartialServer {
            id: value.id,
            owner: value.owner,
            name: value.name,
            description: value.description,
            channels: value.channels,
            categories: value
                .categories
                .map(|categories| categories.into_iter().map(|v| v.into()).collect()),
            system_messages: value.system_messages.map(|v| v.into()),
            roles: value
                .roles
                .map(|roles| roles.into_iter().map(|(k, v)| (k, v.into())).collect()),
            default_permissions: value.default_permissions,
            icon: value.icon.map(|f| f.into()),
            banner: value.banner.map(|f| f.into()),
            flags: value.flags.map(|v| v as u32),
            nsfw: value.nsfw,
            analytics: value.analytics,
            discoverable: value.discoverable,
            premium_until: value.premium_until,
            address: value.address,
            listing: value.listing,
            tag: value.tag,
            // `automod` stays here, everybody gets this
            welcome: value.welcome,
            sounds: value.sounds,
            approximate_member_count: None,
        }
    }
}

impl From<PartialServer> for crate::PartialServer {
    fn from(value: PartialServer) -> crate::PartialServer {
        crate::PartialServer {
            id: value.id,
            owner: value.owner,
            name: value.name,
            description: value.description,
            channels: value.channels,
            categories: value
                .categories
                .map(|categories| categories.into_iter().map(|v| v.into()).collect()),
            system_messages: value.system_messages.map(|v| v.into()),
            roles: value
                .roles
                .map(|roles| roles.into_iter().map(|(k, v)| (k, v.into())).collect()),
            default_permissions: value.default_permissions,
            icon: value.icon.map(|f| f.into()),
            banner: value.banner.map(|f| f.into()),
            flags: value.flags.map(|v| v as i32),
            nsfw: value.nsfw,
            analytics: value.analytics,
            discoverable: value.discoverable,
            premium_until: value.premium_until,
            address: value.address,
            listing: value.listing,
            tag: value.tag,
            welcome: value.welcome,
            sounds: value.sounds,
            automod: None,
        }
    }
}

impl From<crate::FieldsServer> for FieldsServer {
    fn from(value: crate::FieldsServer) -> Self {
        match value {
            crate::FieldsServer::Banner => FieldsServer::Banner,
            crate::FieldsServer::Address => FieldsServer::Address,
            crate::FieldsServer::Listing => FieldsServer::Listing,
            crate::FieldsServer::Tag => FieldsServer::Tag,
            crate::FieldsServer::Welcome => FieldsServer::Welcome,
            crate::FieldsServer::Categories => FieldsServer::Categories,
            crate::FieldsServer::Description => FieldsServer::Description,
            crate::FieldsServer::Icon => FieldsServer::Icon,
            crate::FieldsServer::SystemMessages => FieldsServer::SystemMessages,
        }
    }
}

impl From<FieldsServer> for crate::FieldsServer {
    fn from(value: FieldsServer) -> crate::FieldsServer {
        match value {
            FieldsServer::Banner => crate::FieldsServer::Banner,
            FieldsServer::Address => crate::FieldsServer::Address,
            FieldsServer::Listing => crate::FieldsServer::Listing,
            FieldsServer::Tag => crate::FieldsServer::Tag,
            FieldsServer::Welcome => crate::FieldsServer::Welcome,
            FieldsServer::Categories => crate::FieldsServer::Categories,
            FieldsServer::Description => crate::FieldsServer::Description,
            FieldsServer::Icon => crate::FieldsServer::Icon,
            FieldsServer::SystemMessages => crate::FieldsServer::SystemMessages,
        }
    }
}

impl From<crate::Category> for Category {
    fn from(value: crate::Category) -> Self {
        Category {
            id: value.id,
            title: value.title,
            channels: value.channels,
        }
    }
}

impl From<Category> for crate::Category {
    fn from(value: Category) -> Self {
        crate::Category {
            id: value.id,
            title: value.title,
            channels: value.channels,
        }
    }
}

impl From<crate::SystemMessageChannels> for SystemMessageChannels {
    fn from(value: crate::SystemMessageChannels) -> Self {
        SystemMessageChannels {
            user_joined: value.user_joined,
            user_left: value.user_left,
            user_kicked: value.user_kicked,
            user_banned: value.user_banned,
        }
    }
}

impl From<SystemMessageChannels> for crate::SystemMessageChannels {
    fn from(value: SystemMessageChannels) -> Self {
        crate::SystemMessageChannels {
            user_joined: value.user_joined,
            user_left: value.user_left,
            user_kicked: value.user_kicked,
            user_banned: value.user_banned,
        }
    }
}

impl From<crate::Role> for Role {
    fn from(value: crate::Role) -> Self {
        Role {
            id: value.id,
            name: value.name,
            permissions: value.permissions,
            colour: value.colour,
            hoist: value.hoist,
            rank: value.rank,
            icon: value.icon.map(|f| f.into()),
            owner: value.owner,
        }
    }
}

impl From<Role> for crate::Role {
    fn from(value: Role) -> crate::Role {
        crate::Role {
            id: value.id,
            name: value.name,
            permissions: value.permissions,
            colour: value.colour,
            hoist: value.hoist,
            rank: value.rank,
            icon: value.icon.map(|f| f.into()),
            owner: value.owner,
            automatic: None,
        }
    }
}

impl From<crate::PartialRole> for PartialRole {
    fn from(value: crate::PartialRole) -> Self {
        PartialRole {
            id: value.id,
            name: value.name,
            permissions: value.permissions,
            colour: value.colour,
            hoist: value.hoist,
            rank: value.rank,
            icon: value.icon.map(|f| f.into()),
            owner: value.owner,
        }
    }
}

impl From<PartialRole> for crate::PartialRole {
    fn from(value: PartialRole) -> crate::PartialRole {
        crate::PartialRole {
            id: value.id,
            name: value.name,
            permissions: value.permissions,
            colour: value.colour,
            hoist: value.hoist,
            rank: value.rank,
            icon: value.icon.map(|f| f.into()),
            owner: value.owner,
            automatic: None,
        }
    }
}

impl From<crate::FieldsRole> for FieldsRole {
    fn from(value: crate::FieldsRole) -> Self {
        match value {
            crate::FieldsRole::Colour => FieldsRole::Colour,
            crate::FieldsRole::Icon => FieldsRole::Icon,
        }
    }
}

impl From<FieldsRole> for crate::FieldsRole {
    fn from(value: FieldsRole) -> Self {
        match value {
            FieldsRole::Colour => crate::FieldsRole::Colour,
            FieldsRole::Icon => crate::FieldsRole::Icon,
        }
    }
}

impl From<crate::AuditLogEntryAction> for AuditLogEntryAction {
    fn from(value: crate::AuditLogEntryAction) -> Self {
        match value {
            crate::AuditLogEntryAction::MessageDelete {
                author,
                channel,
                content,
                files,
            } => AuditLogEntryAction::MessageDelete {
                author,
                channel,
                content,
                files,
            },
            crate::AuditLogEntryAction::MessageEdit {
                message,
                author,
                channel,
                before,
                after,
            } => AuditLogEntryAction::MessageEdit {
                message,
                author,
                channel,
                before,
                after,
            },
            crate::AuditLogEntryAction::Automod {
                rule,
                channel,
                content,
            } => AuditLogEntryAction::Automod {
                rule,
                channel,
                content,
            },
            crate::AuditLogEntryAction::BanCreate { user } => {
                AuditLogEntryAction::BanCreate { user }
            }
            crate::AuditLogEntryAction::BanDelete { user } => {
                AuditLogEntryAction::BanDelete { user }
            }
            crate::AuditLogEntryAction::ChannelCreate { channel, name } => {
                AuditLogEntryAction::ChannelCreate { channel, name }
            }
            crate::AuditLogEntryAction::MemberEdit {
                user,
                before,
                after,
            } => AuditLogEntryAction::MemberEdit {
                user,
                before: before.into(),
                after: after.into(),
            },
            crate::AuditLogEntryAction::MemberKick { user } => {
                AuditLogEntryAction::MemberKick { user }
            }
            crate::AuditLogEntryAction::ServerEdit { before, after } => {
                AuditLogEntryAction::ServerEdit {
                    before: before.into(),
                    after: after.into(),
                }
            }
            crate::AuditLogEntryAction::RoleEdit {
                role,
                before,
                after,
            } => AuditLogEntryAction::RoleEdit {
                role,
                before: before.into(),
                after: after.into(),
            },
            crate::AuditLogEntryAction::RoleCreate { role, name } => {
                AuditLogEntryAction::RoleCreate { role, name }
            }
            crate::AuditLogEntryAction::RoleDelete { role, name } => {
                AuditLogEntryAction::RoleDelete { role, name }
            }
            crate::AuditLogEntryAction::RolesReorder { before, after } => {
                AuditLogEntryAction::RolesReorder { before, after }
            }
            crate::AuditLogEntryAction::MessageBulkDelete {
                channel,
                count,
                messages,
            } => AuditLogEntryAction::MessageBulkDelete {
                channel,
                count,
                messages: messages
                    .into_iter()
                    .map(|message| LoggedMessage {
                        author: message.author,
                        content: message.content,
                        files: message.files,
                    })
                    .collect(),
            },
            crate::AuditLogEntryAction::ChannelEdit {
                channel,
                before,
                after,
            } => AuditLogEntryAction::ChannelEdit {
                channel,
                before: before.into(),
                after: after.into(),
            },
            crate::AuditLogEntryAction::ChannelRolePermissionsEdit {
                channel,
                role,
                permissions,
            } => AuditLogEntryAction::ChannelRolePermissionsEdit {
                channel,
                role,
                permissions: permissions.into(),
            },
            crate::AuditLogEntryAction::ChannelDelete { channel, name } => {
                AuditLogEntryAction::ChannelDelete { channel, name }
            }
            crate::AuditLogEntryAction::InviteDelete { invite, channel } => {
                AuditLogEntryAction::InviteDelete { invite, channel }
            }
            crate::AuditLogEntryAction::WebhookCreate {
                webhook,
                name,
                channel,
            } => AuditLogEntryAction::WebhookCreate {
                webhook,
                name,
                channel,
            },
            crate::AuditLogEntryAction::WebhookDelete {
                webhook,
                name,
                channel,
            } => AuditLogEntryAction::WebhookDelete {
                webhook,
                name,
                channel,
            },
            crate::AuditLogEntryAction::EmojiCreate { emoji, name } => {
                AuditLogEntryAction::EmojiCreate { emoji, name }
            }
            crate::AuditLogEntryAction::EmojiUpdate {
                emoji,
                before,
                after,
            } => AuditLogEntryAction::EmojiUpdate {
                emoji,
                before: before.into(),
                after: after.into(),
            },
            crate::AuditLogEntryAction::EmojiDelete { emoji, name } => {
                AuditLogEntryAction::EmojiDelete { emoji, name }
            }
            crate::AuditLogEntryAction::MessagePin {
                message,
                author,
                channel,
            } => AuditLogEntryAction::MessagePin {
                message,
                author,
                channel,
            },
            crate::AuditLogEntryAction::MessageUnpin {
                message,
                author,
                channel,
            } => AuditLogEntryAction::MessageUnpin {
                message,
                author,
                channel,
            },
            crate::AuditLogEntryAction::InviteCreate { invite, channel } => {
                AuditLogEntryAction::InviteCreate { invite, channel }
            }
        }
    }
}

impl From<crate::AuditLogEntry> for AuditLogEntry {
    fn from(value: crate::AuditLogEntry) -> Self {
        AuditLogEntry {
            id: value.id,
            server: value.server,
            reason: value.reason,
            user: value.user,
            target: value.target,
            action: value.action.into(),
        }
    }
}
