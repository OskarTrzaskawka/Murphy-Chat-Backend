use murphy_database::{Account, Database, TeamRights, User, ValidatedTicket};
use murphy_models::v0::TeamPermission;
use murphy_result::{create_error, Error, Result};
use rocket::{
    http::Status,
    request::{FromRequest, Outcome, Request},
};

/// Somebody who may use the panel of the Murphy team
///
/// Every route of the panel asks for this, so hiding the panel in the app is
/// only a convenience. Everybody else gets the same answer as for a page that
/// doesn't exist.
pub struct TeamUser {
    pub user: User,
    pub rights: TeamRights,
    account: Account,
    ticket: Option<ValidatedTicket>,
}

#[async_trait]
impl<'r> FromRequest<'r> for TeamUser {
    type Error = Error;

    async fn from_request(request: &'r Request<'_>) -> Outcome<Self, Self::Error> {
        let user = match request.guard::<User>().await {
            Outcome::Success(user) => user,
            Outcome::Error(error) => return Outcome::Error(error),
            Outcome::Forward(_) => unreachable!(),
        };
        let db = request
            .rocket()
            .state::<Database>()
            .expect("`Database`");
        let nothing = || Outcome::Error((Status::NotFound, create_error!(NotFound)));

        let Ok(Some(rights)) = user.team_rights(db).await else {
            return nothing();
        };
        let Ok(account) = db.fetch_account(&user.id).await else {
            return nothing();
        };
        // a stolen password of somebody on the team must not be enough
        if !rights.owner && !account.mfa.is_active() {
            return Outcome::Error((Status::Forbidden, create_error!(NotElevated)));
        }

        Outcome::Success(TeamUser {
            ticket: request.guard::<ValidatedTicket>().await.succeeded(),
            user,
            rights,
            account,
        })
    }
}

impl TeamUser {
    pub fn may(&self, permission: TeamPermission) -> Result<()> {
        if self.rights.allows(permission) {
            Ok(())
        } else {
            Err(create_error!(NotPrivileged))
        }
    }

    pub fn must_own(&self) -> Result<()> {
        if self.rights.owner {
            Ok(())
        } else {
            Err(create_error!(NotPrivileged))
        }
    }

    /// For things that do a lot of harm in the wrong hands: whoever uses
    /// two-step verification has to confirm them, so an open session or a
    /// stolen one isn't enough
    pub fn confirmed(&self) -> Result<()> {
        if self.account.mfa.is_active() && self.ticket.is_none() {
            Err(create_error!(InvalidCredentials))
        } else {
            Ok(())
        }
    }

    /// Nobody can act on themselves or an owner, and only owners on the team
    pub async fn may_touch(&self, db: &Database, target: &User) -> Result<()> {
        if target.id == self.user.id || target.is_owner() {
            return Err(create_error!(InvalidOperation));
        }
        if !self.rights.owner && target.team_rights(db).await?.is_some() {
            return Err(create_error!(NotPrivileged));
        }
        Ok(())
    }
}
