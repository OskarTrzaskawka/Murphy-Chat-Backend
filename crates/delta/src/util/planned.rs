use std::time::{Duration, SystemTime, UNIX_EPOCH};

use murphy_database::{
    util::idempotency::IdempotencyKey, Database, ScheduledMessage, ServerEvent, AMQP,
    REMINDER_BEFORE,
};
use murphy_models::v0;
use murphy_result::Result;

use crate::routes::send_message;

/// Milliseconds since 1970
pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|time| time.as_millis() as i64)
        .unwrap_or_default()
}

/// Send what was scheduled and remind people of events, for as long as the
/// server runs. Each one is taken out of the database before, so nothing is
/// sent twice if there are several servers.
pub fn start(db: Database, amqp: AMQP) {
    tokio::spawn(async move {
        loop {
            run(&db, &amqp).await.ok();
            tokio::time::sleep(Duration::from_secs(10)).await;
        }
    });
}

/// Do everything that is due by now
pub async fn run(db: &Database, amqp: &AMQP) -> Result<()> {
    while let Some(message) = db.take_scheduled(now()).await? {
        if let Err(error) = send(db, amqp, &message).await {
            // they find it in their list, with the reason
            let kind = serde_json::to_value(&error)
                .ok()
                .and_then(|error| error["type"].as_str().map(str::to_string));
            db.insert_scheduled(&ScheduledMessage {
                error: Some(kind.unwrap_or_else(|| "InternalError".to_string())),
                ..message
            })
            .await?;
        }
    }

    // after a long break there is no point in reminding of what is over
    while let Some(event) = db.claim_event(now(), 2).await? {
        if event.over_at() > now() {
            remind(db, amqp, &event).await;
        }
    }
    while let Some(event) = db.claim_event(now() + REMINDER_BEFORE, 1).await? {
        remind(db, amqp, &event).await;
    }

    for event in db.fetch_events_before(now()).await? {
        if event.over_at() > now() {
            continue;
        }
        if event.weekly {
            db.save_event(&event.next_week(now())).await?;
        } else {
            db.delete_event(&event.id).await?;
        }
    }

    Ok(())
}

async fn send(db: &Database, amqp: &AMQP, message: &ScheduledMessage) -> Result<()> {
    let user = db.fetch_user(&message.user).await?;
    let channel = db.fetch_channel(&message.channel).await?;
    let data = v0::DataMessageSend {
        content: Some(message.text().await),
        replies: Some(message.replies.clone()),
        nonce: None,
        attachments: None,
        embeds: None,
        masquerade: None,
        interactions: None,
        flags: None,
        auto_ack: false,
    };
    let key = IdempotencyKey::unchecked_from_string(message.id.clone());
    send_message(db, amqp, user, channel, data, key)
        .await
        .map(|_| ())
}

/// Write to everybody who wants to come. The time is shown in their own
/// language, so there are no words in here.
async fn remind(db: &Database, amqp: &AMQP, event: &ServerEvent) {
    let Ok(server) = db.fetch_server(&event.server).await else {
        return;
    };
    let seconds = event.starts_at / 1000;
    let place = event
        .channel
        .as_ref()
        .map(|id| format!("\n<#{id}>"))
        .or_else(|| event.place.as_ref().map(|place| format!("\n📍 {place}")))
        .unwrap_or_default();
    let text = format!(
        "⏰ **{}** · {}\n<t:{seconds}:t> (<t:{seconds}:R>){place}",
        event.name, server.name
    );

    for id in &event.interested {
        // they may have left in the meantime
        if db.fetch_member(&event.server, id).await.is_err() {
            continue;
        }
        if let Ok(user) = db.fetch_user(id).await {
            user.send_system_dm(db, amqp, text.clone()).await.ok();
        }
    }
}
