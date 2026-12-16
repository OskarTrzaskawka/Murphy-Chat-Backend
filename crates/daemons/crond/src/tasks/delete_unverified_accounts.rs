use std::time::{Duration, SystemTime};

use murphy_database::Database;
use murphy_result::Result;
use tokio::time::sleep;
use tracing::info;
use ulid::Ulid;

use crate::traced_run;

/// How long someone has to verify their email, 14 days
const LIFETIME: Duration = Duration::from_secs(14 * 24 * 60 * 60);

pub async fn task(db: Database, _: murphy_database::AMQP) -> Result<()> {
    loop {
        traced_run("delete_unverified_accounts", async {
            // ids start with the time at which they were created
            let oldest = Ulid::from_datetime(SystemTime::now() - LIFETIME).to_string();
            let count = db.delete_unverified_accounts(&oldest).await?;

            info!(count, "Deleted accounts that were never verified");

            Ok(())
        })
        .await?;

        sleep(Duration::from_hours(1)).await
    }
}
