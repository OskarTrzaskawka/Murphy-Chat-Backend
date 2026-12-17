use mongodb::options::FindOptions;
use murphy_result::Result;

use crate::{AuditLogEntry, AuditLogQuery, MongoDb};

use super::AbstractAuditLogs;
use crate::util::encryption::data_key;

static COL: &str = "audit_logs";

#[async_trait]
impl AbstractAuditLogs for MongoDb {
    /// Inserts an entry into the server's audit log
    async fn insert_audit_log_entry(&self, entry: &AuditLogEntry) -> Result<()> {
        // what people wrote is encrypted, like in the messages themselves
        let mut entry = entry.clone();
        let id = entry.id.clone();
        let key = data_key().await;
        if let Some((_, texts)) = entry.written() {
            for text in texts.into_iter().flatten() {
                *text = key.encrypt(text, &id)?;
            }
        }

        query!(self, insert_one, COL, &entry).map(|_| ())
    }

    /// Fetches a server's audit logs using the provided query options
    async fn get_server_audit_logs(
        &self,
        server: &str,
        query: AuditLogQuery,
    ) -> Result<Vec<AuditLogEntry>> {
        let mut filter = doc! {
            "server": server
        };

        if let Some(user) = query.user {
            filter.insert("user", user);
        };

        if let Some(target) = query.target {
            filter.insert("target", target);
        }

        if let Some(types) = query.r#type {
            filter.insert("action.type", doc! { "$in": types });
        };

        if let Some(doc) = match (query.before, query.after) {
            (Some(before), Some(after)) => Some(doc! {
                "$lt": before,
                "$gt": after
            }),
            (Some(before), _) => Some(doc! {
                "$lt": before
            }),
            (_, Some(after)) => Some(doc! {
                "$gt": after
            }),
            _ => None,
        } {
            filter.insert("_id", doc);
        };

        let mut entries: Vec<AuditLogEntry> = self
            .find_with_options(
            COL,
            filter,
            FindOptions::builder()
                .limit(query.limit)
                .sort(doc! { "_id": -1 })
                .build(),
        )
        .await
        .map_err(|_| create_database_error!("find", COL))?;

        let key = data_key().await;
        for entry in &mut entries {
            let id = entry.id.clone();
            if let Some((_, texts)) = entry.written() {
                for text in texts.into_iter().flatten() {
                    *text = key.decrypt(text, &id);
                }
            }
        }
        Ok(entries)
    }
}
