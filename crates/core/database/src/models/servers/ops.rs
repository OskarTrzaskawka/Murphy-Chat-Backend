use murphy_result::Result;

use crate::{FieldsRole, FieldsServer, PartialRole, PartialServer, Role, Server};

#[cfg(feature = "mongodb")]
mod mongodb;
mod reference;

#[async_trait]
pub trait AbstractServers: Sync + Send {
    /// Insert a new server into database
    async fn insert_server(&self, server: &Server) -> Result<()>;

    /// Fetch a server by its id
    async fn fetch_server(&self, id: &str) -> Result<Server>;

    /// Fetch a servers by their ids
    async fn fetch_servers<'a>(&self, ids: &'a [String]) -> Result<Vec<Server>>;

    async fn fetch_owned_servers(&self, user_id: &str) -> Result<Vec<Server>>;

    /// Fetch a server by its custom address
    async fn fetch_server_by_address(&self, address: &str) -> Result<Server>;

    /// Fetch a server by its tag, capital and small letters are the same
    async fn fetch_server_by_tag(&self, text: &str) -> Result<Server>;

    /// Fetch every server that asked to be in the public list
    async fn fetch_discoverable_servers(&self) -> Result<Vec<Server>>;

    /// Update a server with new information
    async fn update_server(
        &self,
        id: &str,
        partial: &PartialServer,
        remove: Vec<FieldsServer>,
    ) -> Result<()>;

    /// Delete a server by its id
    async fn delete_server(&self, id: &str) -> Result<()>;

    /// Insert a new role into server object
    async fn insert_role(&self, server_id: &str, role: &Role) -> Result<()>;

    /// Update an existing role on a server
    async fn update_role(
        &self,
        server_id: &str,
        role_id: &str,
        partial: &PartialRole,
        remove: Vec<FieldsRole>,
    ) -> Result<()>;

    /// Delete a role from a server
    ///
    /// Also updates channels and members.
    async fn delete_role(&self, server_id: &str, role_id: &str) -> Result<()>;
}
