use iso8601_timestamp::Timestamp;
use murphy_models::v0::{TeamPermission, UserBadges};
use murphy_result::Result;

use crate::{Database, TeamLogEntry, TeamMember, User};

/// Badges that say that somebody belongs to the team. Only owners give them.
pub const TEAM_BADGES: u32 = UserBadges::Developer as u32
    | UserBadges::Founder as u32
    | UserBadges::PlatformModeration as u32;

/// What somebody may do in the panel of the team
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TeamRights {
    /// Everything, and who else is on the team
    pub owner: bool,
    pub permissions: u32,
}

impl TeamRights {
    pub fn allows(&self, permission: TeamPermission) -> bool {
        self.owner || self.permissions & permission as u32 != 0
    }
}

impl User {
    /// Founders own the app. Their badge can't be given in any panel, only by
    /// another founder.
    pub fn is_owner(&self) -> bool {
        self.bot.is_none()
            && self.badges.unwrap_or_default() & UserBadges::Founder as i32 != 0
    }

    /// What this person may do in the panel, nothing for everybody else
    pub async fn team_rights(&self, db: &Database) -> Result<Option<TeamRights>> {
        if self.bot.is_some() {
            return Ok(None);
        }
        if self.is_owner() {
            return Ok(Some(TeamRights {
                owner: true,
                permissions: TeamPermission::ALL,
            }));
        }

        let mut member = db.fetch_team_member(&self.id).await?;
        if member.is_none() {
            // somebody let them in by their id on Discord
            for link in db.fetch_discord_links(&self.id).await? {
                let pending = format!("discord:{}", link.id);
                if let Some(found) = db.fetch_team_member(&pending).await? {
                    let found = TeamMember {
                        id: self.id.clone(),
                        ..found
                    };
                    db.save_team_member(&found).await?;
                    db.delete_team_member(&pending).await?;
                    member = Some(found);
                    break;
                }
            }
        }

        Ok(member.map(|member| TeamRights {
            owner: false,
            permissions: member.permissions as u32 & TeamPermission::ALL,
        }))
    }
}

impl TeamLogEntry {
    /// Write down what somebody on the team has done
    pub async fn write(
        db: &Database,
        user: &User,
        action: &str,
        target: Option<(&str, &str)>,
        reason: Option<String>,
    ) -> Result<()> {
        db.insert_team_log(&TeamLogEntry {
            id: ulid::Ulid::new().to_string(),
            user: user.id.clone(),
            action: action.to_string(),
            target: target.map(|(id, _)| id.to_string()),
            name: target.map(|(_, name)| name.to_string()),
            reason: reason
                .map(|reason| reason.trim().to_string())
                .filter(|reason| !reason.is_empty()),
        })
        .await
    }
}

impl TeamMember {
    pub fn new(id: String, permissions: u32, note: Option<String>, added_by: &User) -> TeamMember {
        TeamMember {
            id,
            permissions: (permissions & TeamPermission::ALL) as i64,
            note: note.filter(|note| !note.trim().is_empty()),
            added_by: added_by.id.clone(),
            added_at: Timestamp::now_utc(),
        }
    }
}
