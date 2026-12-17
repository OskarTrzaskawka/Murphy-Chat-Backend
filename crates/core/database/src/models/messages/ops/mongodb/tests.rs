use bson::Document;
use lapin::{options::ExchangeDeclareOptions, types::FieldTable, ExchangeKind};

use super::search_terms;
use murphy_models::v0::{Embed, Text};
use crate::{
    Database, Message, MessageFilter, MessageQuery, MessageTimePeriod, PartialMessage,
};

fn find(query: Option<&str>) -> MessageQuery {
    MessageQuery {
        limit: Some(10),
        filter: MessageFilter {
            channel: Some("channel".to_string()),
            query: query.map(str::to_string),
            ..Default::default()
        },
        time_period: MessageTimePeriod::Absolute {
            before: None,
            after: None,
            sort: None,
        },
    }
}

#[tokio::test]
async fn the_database_never_sees_what_people_write() {
    database_test!(|db| async move {
        let Database::MongoDb(mongo) = &db else { return };
        let stored = |id: &'static str| {
            let col = mongo.col::<Document>("messages");
            async move { col.find_one(doc! { "_id": id }).await.unwrap().unwrap() }
        };

        // messages and a login from before this was added
        db.migrate_database().await.unwrap();
        mongo
            .col::<Document>("migrations")
            .update_many(doc! {}, doc! { "$set": { "revision": 56_i32 } })
            .await
            .unwrap();
        mongo
            .col::<Document>("messages")
            .insert_one(doc! {
                "_id": "1", "channel": "channel", "author": "a", "content": "Old SECRET text"
            })
            .await
            .unwrap();
        mongo
            .col::<Document>("sessions")
            .insert_one(doc! {
                "_id": "session", "user_id": "a", "token": "old token", "name": "Phone",
                "last_seen": bson::DateTime::now().try_to_rfc3339_string().unwrap()
            })
            .await
            .unwrap();
        for _ in 0..2 {
            db.migrate_database().await.unwrap();
        }
        assert!(db.fetch_session_by_token("old token").await.is_ok());

        db.insert_message(&Message {
            id: "2".to_string(),
            channel: "channel".to_string(),
            author: "a".to_string(),
            content: Some("New secret words".to_string()),
            embeds: Some(vec![Embed::Text(Text {
                title: Some("A secret title".to_string()),
                footer: Some("A secret footer".to_string()),
                ..Default::default()
            })]),
            ..Default::default()
        })
        .await
        .unwrap();

        let embed = format!("{:?}", stored("2").await.get_array("embeds").unwrap());
        assert!(embed.contains("enc1:") && !embed.contains("ecret"));
        let message = db.fetch_message("2").await.unwrap();
        let Some([Embed::Text(embed)]) = message.embeds.as_deref() else {
            panic!("the embed is gone")
        };
        assert_eq!(embed.title.as_deref(), Some("A secret title"));
        assert_eq!(embed.footer.as_deref(), Some("A secret footer"));

        for id in ["1", "2"] {
            let content = stored(id).await.get_str("content").unwrap().to_string();
            assert!(content.starts_with("enc1:") && !content.contains("ecret"));
        }

        // everyone who may read them still can
        let message = db.fetch_message("1").await.unwrap();
        assert_eq!(message.content.as_deref(), Some("Old SECRET text"));
        assert_eq!(db.fetch_messages(find(None)).await.unwrap().len(), 2);
        let ids = ["1".to_string(), "2".to_string()];
        assert!(db
            .fetch_messages_by_id(&ids)
            .await
            .unwrap()
            .iter()
            .all(|message| message.content.as_ref().unwrap().ends_with(['t', 's'])));

        // and search
        let found = db.fetch_messages(find(Some("secret"))).await.unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].id, "2");
        let found = db.fetch_messages(find(Some("\"secret text\""))).await.unwrap();
        assert_eq!(found.len(), 1);

        db.update_message(
            "2",
            &PartialMessage {
                content: Some("Edited".to_string()),
                ..Default::default()
            },
            vec![],
        )
        .await
        .unwrap();
        assert!(stored("2").await.get_str("content").unwrap().starts_with("enc1:"));
        let message = db.fetch_message("2").await.unwrap();
        assert_eq!(message.content.as_deref(), Some("Edited"));
    });
}

#[test]
fn search_understands_words_and_phrases() {
    assert_eq!(search_terms("Hello World"), ["hello", "world"]);
    assert_eq!(
        search_terms("say \"good morning\" now"),
        ["say", "good morning", "now"]
    );
    assert!(search_terms("  \"\" ").is_empty());
}
