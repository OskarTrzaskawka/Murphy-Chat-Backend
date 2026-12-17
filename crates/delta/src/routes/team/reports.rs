use murphy_database::{
    iso8601_timestamp::Timestamp, Database, Report, SnapshotContent, TeamLogEntry,
};
use murphy_models::v0::{self, ReportStatus, ReportedContent, TeamPermission};
use murphy_result::{create_error, Result};
use rocket::{serde::json::Json, State};
use validator::Validate;

use super::describe;
use crate::util::team::TeamUser;

/// Reports on one page
const PAGE: i64 = 30;

async fn person(db: &Database, id: Option<String>) -> Option<v0::TeamPerson> {
    let user = db.fetch_user(&id?).await.ok()?;
    describe(db, user).await.ok()
}

async fn describe_report(db: &Database, report: Report) -> Result<v0::TeamReport> {
    let (kind, target, why) = match &report.content {
        ReportedContent::Message { id, report_reason } => {
            ("Message", id.clone(), format!("{report_reason:?}"))
        }
        ReportedContent::Server { id, report_reason } => {
            ("Server", id.clone(), format!("{report_reason:?}"))
        }
        ReportedContent::User {
            id, report_reason, ..
        } => ("User", id.clone(), format!("{report_reason:?}")),
    };

    // how it was when somebody complained, it may be gone by now
    let mut content = None;
    let mut about = (kind == "User").then(|| target.clone());
    for snapshot in db.fetch_snapshots(&report.id).await? {
        match snapshot.content {
            SnapshotContent::Message { message, .. } => {
                about.get_or_insert(message.author);
                content = message.content;
            }
            SnapshotContent::Server(server) => {
                about.get_or_insert(server.owner);
                content = Some(server.name);
            }
            SnapshotContent::User(_) => {}
        }
    }

    Ok(v0::TeamReport {
        author: person(db, Some(report.author_id)).await,
        about: person(db, about).await,
        kind: kind.to_string(),
        target,
        why,
        content,
        context: report.additional_context,
        status: match report.status {
            ReportStatus::Created {} => "Created",
            ReportStatus::Rejected { .. } => "Rejected",
            ReportStatus::Resolved { .. } => "Resolved",
        }
        .to_string(),
        notes: report.notes,
        id: report.id,
    })
}

#[get("/reports?<status>&<before>")]
pub async fn list_reports(
    db: &State<Database>,
    team: TeamUser,
    status: Option<&str>,
    before: Option<&str>,
) -> Result<Json<Vec<v0::TeamReport>>> {
    team.may(TeamPermission::Reports)?;

    let mut reports = vec![];
    for report in db
        .fetch_reports(status.unwrap_or("Created"), before, PAGE)
        .await?
    {
        reports.push(describe_report(db, report).await?);
    }
    Ok(Json(reports))
}

#[patch("/reports/<id>", data = "<data>")]
pub async fn edit_report(
    db: &State<Database>,
    team: TeamUser,
    id: &str,
    data: Json<v0::DataTeamReport>,
) -> Result<Json<v0::TeamReport>> {
    team.may(TeamPermission::Reports)?;
    let data = data.into_inner();
    data.validate().map_err(|error| {
        create_error!(FailedValidation {
            error: error.to_string()
        })
    })?;

    let closed_at = Some(Timestamp::now_utc());
    let mut report = db.fetch_report(id).await?;
    report.status = match data.status.as_str() {
        "Created" => ReportStatus::Created {},
        "Resolved" => ReportStatus::Resolved { closed_at },
        "Rejected" => ReportStatus::Rejected {
            rejection_reason: data.notes.clone(),
            closed_at,
        },
        _ => return Err(create_error!(InvalidProperty)),
    };
    report.notes = data.notes.clone();
    db.save_report(&report).await?;
    TeamLogEntry::write(
        db,
        &team.user,
        "report",
        Some((&report.id, &data.status)),
        Some(data.notes),
    )
    .await?;

    describe_report(db, report).await.map(Json)
}
