use std::time::Duration;

use murphy_database::Database;
use murphy_result::Result;
use tokio::time::sleep;
use tracing::{info, warn};

use crate::traced_run;

/// Give people their account back once their suspension is over
pub async fn task(db: Database, _: murphy_database::AMQP) -> Result<()> {
    loop {
        traced_run("end_suspensions", async {
            for mut user in db.fetch_users_to_unsuspend().await? {
                let id = user.id.clone();
                match user.unsuspend(&db).await {
                    Ok(()) => info!(id, "Suspension is over"),
                    Err(error) => warn!(id, ?error, "Could not end a suspension"),
                }
            }

            Ok(())
        })
        .await?;

        sleep(Duration::from_mins(5)).await
    }
}
