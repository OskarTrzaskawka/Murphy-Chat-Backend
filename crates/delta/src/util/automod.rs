use std::hash::{DefaultHasher, Hash, Hasher};

use iso8601_timestamp::{Duration, Timestamp};
use murphy_config::config;
use murphy_database::{
    check_text, AuditLogEntryAction, Database, Member, PartialMember, Server, User,
};
use murphy_models::v0::{AutomodRule, SendableEmbed, ServerAutomod};
use murphy_permissions::{ChannelPermission, PermissionValue};
use murphy_result::{create_error, Result};
use redis_kiss::{get_connection, redis::AsyncCommands};

/// This many messages within `SPAM_SECONDS` are too many
const SPAM_MESSAGES: u32 = 6;
const SPAM_SECONDS: usize = 5;
/// This many times the same message within `SAME_SECONDS` is too often
const SAME_MESSAGES: u32 = 4;
const SAME_SECONDS: usize = 60;
/// This many people within a minute look like a raid
const RAID_JOINS: u32 = 15;
const RAID_PAUSE_SECONDS: usize = 600;

/// Count something, starting over after some seconds. 0 if it can't be counted.
async fn count(key: String, seconds: usize) -> u32 {
    let Ok(conn) = get_connection().await else {
        return 0;
    };
    let mut conn = conn.into_inner();
    let count: u32 = conn.incr(&key, 1).await.unwrap_or(0);
    if count == 1 {
        conn.expire::<_, ()>(&key, seconds).await.ok();
    }
    count
}

async fn is_spam(server: &str, user: &str, text: &str) -> bool {
    if count(format!("automod:spam:{server}:{user}"), SPAM_SECONDS).await >= SPAM_MESSAGES {
        return true;
    }

    let mut hasher = DefaultHasher::new();
    text.trim().to_lowercase().hash(&mut hasher);
    // a short "ok" is nothing to worry about
    text.trim().len() > 3
        && count(
            format!("automod:same:{server}:{user}:{:x}", hasher.finish()),
            SAME_SECONDS,
        )
        .await
            >= SAME_MESSAGES
}

/// Refuse a message that the rules of the server don't allow
///
/// Staff, bots and exempt roles and channels may write what they want.
#[allow(clippy::too_many_arguments)]
pub async fn check_message(
    db: &Database,
    server: &Server,
    channel: &str,
    user: &User,
    member: Option<&Member>,
    permissions: &PermissionValue,
    content: Option<&str>,
    embeds: &[SendableEmbed],
    is_new: bool,
) -> Result<()> {
    let Some(rules) = &server.automod else {
        return Ok(());
    };
    if user.bot.is_some()
        || user.id == server.owner
        || permissions.has_channel_permission(ChannelPermission::ManageMessages)
        || rules.exempt_channels.iter().any(|id| id == channel)
        || member.is_some_and(|member| {
            member.roles.iter().any(|id| rules.exempt_roles.contains(id))
        })
    {
        return Ok(());
    }

    let mut text = content.unwrap_or_default().to_string();
    for embed in embeds {
        for part in [&embed.title, &embed.description, &embed.footer, &embed.url]
            .into_iter()
            .flatten()
        {
            text.push('\n');
            text.push_str(part);
        }
    }

    let rule = match check_text(rules, &text, &own_host().await) {
        Some(rule) => rule,
        None if is_new && rules.spam && is_spam(&server.id, &user.id, &text).await => {
            AutomodRule::Spam
        }
        None => return Ok(()),
    };

    punish(db, server, channel, user, member, rules, rule, text).await;
    Err(create_error!(BlockedByAutomod {
        rule: format!("{rule:?}")
    }))
}

/// Address of the website without the protocol
async fn own_host() -> String {
    let app = config().await.hosts.app;
    app.split("://")
        .last()
        .and_then(|rest| rest.split('/').next())
        .unwrap_or_default()
        .to_string()
}

#[allow(clippy::too_many_arguments)]
async fn punish(
    db: &Database,
    server: &Server,
    channel: &str,
    user: &User,
    member: Option<&Member>,
    rules: &ServerAutomod,
    rule: AutomodRule,
    text: String,
) {
    if rules.timeout > 0 {
        if let Some(mut member) = member.cloned() {
            let until = Timestamp::now_utc() + Duration::minutes(rules.timeout.into());
            let partial = PartialMember {
                timeout: Some(until),
                ..Default::default()
            };
            member.update(db, partial, vec![]).await.ok();
        }
    }

    AuditLogEntryAction::Automod {
        rule,
        channel: Some(channel.to_string()),
        content: Some(text).filter(|text| !text.is_empty()),
    }
    .insert(
        db,
        server.id.clone(),
        None,
        user.id.clone(),
        Some(user.id.clone()),
    )
    .await;
}

/// Refuse new members for a while after many joined at once
pub async fn check_join(db: &Database, server: &Server, user: &User) -> Result<()> {
    if !server.automod.as_ref().is_some_and(|rules| rules.raid) {
        return Ok(());
    }

    let pause = format!("automod:paused:{}", server.id);
    if let Ok(conn) = get_connection().await {
        if conn.into_inner().exists(&pause).await.unwrap_or(false) {
            return Err(create_error!(JoiningPaused));
        }
    }

    if count(format!("automod:joins:{}", server.id), 60).await < RAID_JOINS {
        return Ok(());
    }

    if let Ok(conn) = get_connection().await {
        conn.into_inner()
            .set_ex::<_, _, ()>(&pause, 1, RAID_PAUSE_SECONDS)
            .await
            .ok();
    }
    AuditLogEntryAction::Automod {
        rule: AutomodRule::Raid,
        channel: None,
        content: None,
    }
    .insert(db, server.id.clone(), None, user.id.clone(), None)
    .await;
    Err(create_error!(JoiningPaused))
}
