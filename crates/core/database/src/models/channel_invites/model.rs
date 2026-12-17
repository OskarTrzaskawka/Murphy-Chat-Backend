use iso8601_timestamp::{Timestamp};
use murphy_result::{create_error, Result};

use crate::{Channel, Database, Server, User};

static ALPHABET: [char; 54] = [
    '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', 'A', 'B', 'C', 'D', 'E', 'F', 'G', 'H', 'J',
    'K', 'M', 'N', 'P', 'Q', 'R', 'S', 'T', 'V', 'W', 'X', 'Y', 'Z', 'a', 'b', 'c', 'd', 'e', 'f',
    'g', 'h', 'j', 'k', 'm', 'n', 'p', 'q', 'r', 's', 't', 'v', 'w', 'x', 'y', 'z',
];

auto_derived!(
    /// Invite
    #[serde(tag = "type")]
    pub enum Invite {
        /// Invite to a specific server channel
        Server {
            /// Invite code
            #[serde(rename = "_id")]
            code: String,
            /// Id of the server this invite points to
            server: String,
            /// Id of user who created this invite
            creator: String,
            /// Id of the server channel this invite points to
            channel: String,
            #[serde(skip_serializing_if = "Option::is_none")]
            max_uses: Option<u64>,
            #[serde(default)]
            uses: u64,
            #[serde(skip_serializing_if = "Option::is_none")]
            expires: Option<Timestamp>,
        },
        /// Invite to a group channel
        Group {
            /// Invite code
            #[serde(rename = "_id")]
            code: String,
            /// Id of user who created this invite
            creator: String,
            /// Id of the group channel this invite points to
            channel: String,
            /// Maximum number of times this invite can be used
            #[serde(skip_serializing_if = "Option::is_none")]
            max_uses: Option<u64>,
            /// The amount of times this invite is used
            #[serde(default)]
            uses: u64,
            /// Timestamp of when this invite expires
            #[serde(skip_serializing_if = "Option::is_none")]
            expires: Option<Timestamp>,
        }, /* User {
               code: String,
               user: String
           } */
    }
);

#[allow(clippy::disallowed_methods)]
impl Invite {
    /// Get the invite code for this invite
    pub fn code(&'_ self) -> &'_ str {
        match self {
            Invite::Server { code, .. } | Invite::Group { code, .. } => code,
        }
    }

    /// Get the ID of the user who created this invite
    pub fn creator(&'_ self) -> &'_ str {
        match self {
            Invite::Server { creator, .. } | Invite::Group { creator, .. } => creator,
        }
    }

    /// Create a new invite from given information
    pub async fn create_channel_invite(
        db: &Database,
        creator: &User,
        channel: &Channel,
        max_uses: Option<u64>,
        expires: Option<Timestamp>,
    ) -> Result<Invite> {
        let code = nanoid::nanoid!(8, &ALPHABET);

        let invite = match &channel {
            Channel::Group { id, .. } => Ok(Invite::Group {
                code,
                creator: creator.id.clone(),
                channel: id.clone(),
                max_uses,
                uses: 0,
                expires,
            }),
            Channel::TextChannel { id, server, .. } => {
                Ok(Invite::Server {
                    code,
                    creator: creator.id.clone(),
                    server: server.clone(),
                    channel: id.clone(),
                    max_uses,
                    uses: 0,
                    expires,
                })
            }
            _ => Err(create_error!(InvalidOperation)),
        }?;

        db.insert_invite(&invite).await?;
        Ok(invite)
    }
    
    /// Invite that isn't stored, because the server itself lets people in
    fn open_door(server: Server, code: &str) -> Result<Invite> {
        let channel = server
            .channels
            .into_iter()
            .next()
            .ok_or_else(|| create_error!(NotFound))?;

        Ok(Invite::Server {
            code: code.to_string(),
            server: server.id,
            creator: server.owner,
            channel,
            max_uses: None,
            uses: 0,
            expires: None,
        })
    }

    /// Resolve an invite by its ID, by a public server ID, by a custom address or
    /// by `~` and the tag of a server
    pub async fn find(db: &Database, code: &str) -> Result<Invite> {
        // nothing else can contain this character
        if let Some(text) = code.strip_prefix('~') {
            let server = db.fetch_server_by_tag(text).await?;
            let open = server.tag.as_ref().is_some_and(|tag| tag.open);
            return if open && server.has_premium() {
                Invite::open_door(server, code)
            } else {
                Err(create_error!(NotFound))
            };
        }

        if let Ok(invite) = db.fetch_invite(code).await {
            return Ok(invite);
        } else if let Ok(server) = db.fetch_server(code).await {
            if server.discoverable {
                return Invite::open_door(server, code);
            }
        } else if let Ok(server) = db.fetch_server_by_address(&code.to_lowercase()).await {
            // the address waits for the owner in case they get Premium again
            if server.has_premium() {
                let address = server.address.clone().unwrap_or_default();
                return Invite::open_door(server, &address);
            }
        }

        Err(create_error!(NotFound))
    }
}
