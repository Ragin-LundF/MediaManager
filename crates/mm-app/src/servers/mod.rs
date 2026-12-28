//! Media servers in the user's network.

mod refresh;

use std::path::PathBuf;

use mm_domain::profile::MediaServer;
use mm_domain::servers::ServerConnection;
use mm_providers::{MediaServerClient, ProviderError, contains_folder};

use crate::app::Core;
use crate::settings::Secret;
use crate::{App, Error, Reply, Result};
pub(crate) use refresh::ServerRefresh;

/// What a test of a connection found out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerCheck {
    /// What the server calls itself.
    pub name: String,
    /// Folders of libraries that are in no library of the server, each with the path that was looked for there.
    pub unknown_folders: Vec<(PathBuf, String)>,
}

impl App {
    /// Asks a server who it is, with the stored secret and an address that may not be stored yet.
    pub fn test_server(&self, server: MediaServer, connection: ServerConnection) -> Reply<ServerCheck> {
        self.run(move |core| {
            // The user sees the address next to the button.
            core.consents.trust(server, &connection.address).map_err(Error::DataFolder)?;
            let client = client(core, server, &connection)?;
            let info = core.jobs.runtime().block_on(client.check())?;
            let roots = core.store.libraries()?.into_iter().flat_map(|library| library.roots);
            let mut unknown_folders = Vec::new();
            for root in roots.filter(|_| !info.folders.is_empty()) {
                let there = connection.path_there(&root.path);
                let is_known = |folder: &String| contains_folder(folder, &there) || contains_folder(&there, folder);
                if !info.folders.iter().any(is_known) {
                    unknown_folders.push((root.path, there));
                }
            }
            Ok(ServerCheck { name: info.name, unknown_folders })
        })
    }
}

pub(crate) fn client(core: &Core, server: MediaServer, connection: &ServerConnection) -> Result<MediaServerClient> {
    if core.offline.is_some() {
        return Err(Error::ReadOnly);
    }
    if connection.address.trim().is_empty() {
        return Err(ProviderError::InvalidAddress.into());
    }
    if !core.consents.trusts(server, &connection.address) {
        return Err(Error::UnconfirmedServer);
    }
    let secret = core.secrets.get(&Secret::Server(server).name())?;
    Ok(MediaServerClient::new(server, &connection.address, secret.as_deref())?)
}
