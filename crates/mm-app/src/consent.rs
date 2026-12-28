//! What the user has allowed on this computer: own commands, and in a portable folder also programs and media servers.
//!
//! It is not kept with the data, because that can be restored, edited, or put next to the app by somebody else, and would
//! allow itself. Only hashes are stored, each with the data folder it counts for.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use mm_domain::commands::UserCommand;
use mm_domain::profile::MediaServer;
use mm_domain::settings::Settings;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;

use crate::app::Core;
use crate::{Error, Result};

const FILE: &str = "consents.json";

/// All that counts for one data folder.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Allowed {
    commands: BTreeSet<String>,
    /// Programs and servers of a portable folder that the user has set or checked here. `None` for the user's own folder,
    /// where all of them count.
    known: Option<BTreeSet<String>>,
}

type AllFolders = BTreeMap<String, Allowed>;

pub(crate) struct Consents {
    config: PathBuf,
    folder: String,
    allowed: Mutex<Allowed>,
}

/// Whether the user has agreed to use this data folder, which came with the app.
///
/// # Errors
/// [`Error::ForeignFolder`] when it belongs to somebody else.
pub fn is_confirmed(config: &Path, data: &Path) -> Result<bool> {
    check_owner(data)?;
    Ok(read(config).contains_key(&id_of(data)))
}

/// The user agrees to use this data folder, but has not seen yet what is in it.
///
/// # Errors
/// [`Error::ForeignFolder`], or [`Error::DataFolder`] when this cannot be stored.
pub fn confirm(config: &Path, data: &Path) -> Result<()> {
    check_owner(data)?;
    let allowed = Allowed { known: Some(BTreeSet::new()), ..Allowed::default() };
    write(config, id_of(data), allowed).map_err(Error::DataFolder)
}

#[cfg_attr(not(unix), expect(clippy::unnecessary_wraps, reason = "the same call everywhere"))]
fn check_owner(data: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        let owner = fs::metadata(data).map_err(Error::DataFolder)?.uid();
        if owner != rustix::process::geteuid().as_raw() {
            return Err(Error::ForeignFolder);
        }
    }
    let _ = data;
    Ok(())
}

impl Consents {
    pub fn load(config: &Path, data: &Path) -> Self {
        let folder = id_of(data);
        let allowed = read(config).remove(&folder).unwrap_or_default();
        Self { config: config.to_owned(), folder, allowed: Mutex::new(allowed) }
    }

    /// Settings as they were stored, with nothing the user has not allowed.
    pub fn apply(&self, mut settings: Settings) -> Settings {
        let allowed = self.lock();
        for command in &mut settings.commands {
            command.is_allowed = allowed.commands.contains(&self.command(command));
        }
        if let Some(known) = &allowed.known {
            for (name, path) in programs(&mut settings) {
                path.take_if(|path| !known.contains(&self.program(name, path)));
            }
        }
        settings
    }

    /// `settings` come from the user, who saw what [`Self::apply`] left of `before`.
    pub fn keep(&self, before: &Settings, settings: &Settings) -> io::Result<()> {
        let mut settings = settings.clone();
        self.change(|allowed| {
            let commands = settings.commands.iter().filter(|command| command.is_allowed);
            allowed.commands = commands.map(|command| self.command(command)).collect();
            let Some(known) = &mut allowed.known else { return };
            let is_new = |server| {
                settings.servers.get(server).map(|now| &now.address)
                    != before.servers.get(server).map(|then| &then.address)
            };
            let servers = settings.servers.iter().filter_map(|(server, connection)| {
                let id = self.server(*server, &connection.address);
                (is_new(server) || known.contains(&id)).then_some(id)
            });
            let mut now: BTreeSet<String> = servers.collect();
            for (name, path) in programs(&mut settings) {
                now.extend(path.as_ref().map(|path| self.program(name, path)));
            }
            *known = now;
        })
    }

    /// Whether the server at this address may get the stored key.
    pub fn trusts(&self, server: MediaServer, address: &str) -> bool {
        self.lock().known.as_ref().is_none_or(|known| known.contains(&self.server(server, address)))
    }

    pub fn trust(&self, server: MediaServer, address: &str) -> io::Result<()> {
        self.change(|allowed| {
            if let Some(known) = &mut allowed.known {
                known.insert(self.server(server, address));
            }
        })
    }

    /// For other data in the same folder.
    pub fn forget_commands(&self) -> io::Result<()> {
        self.change(|allowed| allowed.commands.clear())
    }

    fn change(&self, change: impl FnOnce(&mut Allowed)) -> io::Result<()> {
        let mut allowed = self.lock();
        let mut new = allowed.clone();
        change(&mut new);
        if new != *allowed {
            write(&self.config, self.folder.clone(), new.clone())?;
            *allowed = new;
        }
        Ok(())
    }

    fn command(&self, command: &UserCommand) -> String {
        let arguments = command.arguments.iter().map(String::as_bytes);
        // Also whether it runs by itself.
        let first = [
            command.program.as_os_str().as_encoded_bytes(),
            if command.after_match { b"after match" } else { b"" },
            if command.after_rename { b"after rename" } else { b"" },
        ];
        self.id("command", first.into_iter().chain(arguments))
    }

    fn program(&self, name: &str, path: &Path) -> String {
        self.id(name, [path.as_os_str().as_encoded_bytes()])
    }

    fn server(&self, server: MediaServer, address: &str) -> String {
        self.id(server.name(), [address.trim().as_bytes()])
    }

    fn id<'a>(&'a self, kind: &'a str, parts: impl IntoIterator<Item = &'a [u8]>) -> String {
        hash([self.folder.as_bytes(), kind.as_bytes()].into_iter().chain(parts))
    }

    fn lock(&self) -> MutexGuard<'_, Allowed> {
        self.allowed.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Core {
    /// The settings with nothing in them that the user has not allowed on this computer.
    pub fn settings(&self) -> mm_store::Result<Settings> {
        Ok(self.consents.apply(self.store.settings()?))
    }
}

fn programs(settings: &mut Settings) -> [(&'static str, &mut Option<PathBuf>); 2] {
    [("ffprobe", &mut settings.scan.ffprobe_path), ("yt-dlp", &mut settings.trailers.ytdlp_path)]
}

fn id_of(data: &Path) -> String {
    let data = data.canonicalize().unwrap_or_else(|_| data.to_owned());
    hash([data.as_os_str().as_encoded_bytes()])
}

/// The lengths keep apart what belongs to different parts.
fn hash<'a>(parts: impl IntoIterator<Item = &'a [u8]>) -> String {
    let mut hash = Sha256::new();
    for part in parts {
        hash.update((part.len() as u64).to_le_bytes());
        hash.update(part);
    }
    hash.finalize().iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    })
}

/// What cannot be read allows nothing.
fn read(config: &Path) -> AllFolders {
    let content = match fs::read(config.join(FILE)) {
        Ok(content) => content,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return AllFolders::new(),
        Err(error) => {
            tracing::warn!(%error, "what the user has allowed cannot be read");
            return AllFolders::new();
        }
    };
    serde_json::from_slice(&content).unwrap_or_else(|error| {
        tracing::warn!(%error, "what the user has allowed cannot be read");
        AllFolders::new()
    })
}

/// shortcut: of two apps with different data folders that write at the same moment one is forgotten, which only means that
/// it asks again; lock the file when that happens to somebody.
fn write(config: &Path, folder: String, allowed: Allowed) -> io::Result<()> {
    fs::create_dir_all(config)?;
    let mut all = read(config);
    all.insert(folder, allowed);
    let file = NamedTempFile::new_in(config)?;
    serde_json::to_writer_pretty(&file, &all)?;
    file.as_file().sync_all()?;
    file.persist(config.join(FILE))?;
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use mm_domain::servers::ServerConnection;

    use super::*;

    fn settings(program: &str, arguments: &[&str]) -> Settings {
        let arguments = arguments.iter().map(|argument| (*argument).to_owned()).collect();
        let command = UserCommand { program: program.into(), arguments, is_allowed: true, ..UserCommand::default() };
        Settings { commands: vec![command], ..Settings::default() }
    }

    #[test]
    fn a_permission_counts_for_one_command_in_one_data_folder() {
        let temp = tempfile::tempdir().unwrap();
        let folder = |name: &str| {
            let folder = temp.path().join(name);
            fs::create_dir_all(&folder).unwrap();
            folder
        };
        let (config, data, other) = (temp.path().join("config"), folder("data"), folder("other"));
        let given = settings("/bin/a", &["b", "c"]);
        Consents::load(&config, &data).keep(&Settings::default(), &given).unwrap();
        let is_allowed =
            |data: &Path, settings: Settings| Consents::load(&config, data).apply(settings).commands[0].is_allowed;
        assert!(is_allowed(&data, given.clone()));
        assert!(!is_allowed(&other, given.clone()));
        assert!(!is_allowed(&data, settings("/bin/a", &["bc"])));
        let mut by_itself = given.clone();
        by_itself.commands[0].after_match = true;
        assert!(!is_allowed(&data, by_itself), "somebody else switched it on");
        assert!(!is_allowed(&data, settings("/bin/b", &["b", "c"])));
        fs::write(config.join(FILE), "broken").unwrap();
        assert!(!is_allowed(&data, given.clone()));
        Consents::load(&config, &data).keep(&given, &given).unwrap();
        Consents::load(&config, &data).keep(&given, &Settings::default()).unwrap();
        assert!(!is_allowed(&data, given), "a deleted command is not remembered");
    }

    #[test]
    fn programs_and_servers_of_a_portable_folder_count_once_the_user_has_set_them() {
        let temp = tempfile::tempdir().unwrap();
        let (config, data) = (temp.path().join("config"), temp.path());
        assert!(!is_confirmed(&config, data).unwrap());
        confirm(&config, data).unwrap();
        assert!(is_confirmed(&config, data).unwrap());
        let mut planted = Settings::default();
        planted.scan.ffprobe_path = Some("/theirs/ffprobe".into());
        planted.trailers.ytdlp_path = Some("/theirs/yt-dlp".into());
        let address = |address: &str| ServerConnection { address: address.to_owned(), ..ServerConnection::default() };
        planted.servers.insert(MediaServer::Plex, address("http://theirs.test"));

        let consents = Consents::load(&config, data);
        let shown = consents.apply(planted.clone());
        assert_eq!((&shown.scan.ffprobe_path, &shown.trailers.ytdlp_path), (&None, &None));
        // Saving something else does not mean that the user looked at the address.
        consents.keep(&planted, &shown).unwrap();
        assert!(!consents.trusts(MediaServer::Plex, "http://theirs.test"));
        let mut own = shown.clone();
        own.trailers.ytdlp_path = Some("/mine/yt-dlp".into());
        own.servers.insert(MediaServer::Plex, address("http://mine.test"));
        consents.keep(&shown, &own).unwrap();
        consents.keep(&own, &own).unwrap();
        let consents = Consents::load(&config, data);
        assert_eq!(consents.apply(own.clone()), own);
        assert!(consents.trusts(MediaServer::Plex, "http://mine.test"));
        assert!(!consents.trusts(MediaServer::Kodi, "http://mine.test"));
        consents.trust(MediaServer::Plex, "http://theirs.test").unwrap();
        assert!(Consents::load(&config, data).trusts(MediaServer::Plex, "http://theirs.test"));
    }

    #[test]
    fn a_folder_of_somebody_else_is_refused() {
        if rustix::process::geteuid().is_root() {
            return;
        }
        let config = tempfile::tempdir().unwrap();
        assert!(matches!(is_confirmed(config.path(), Path::new("/")), Err(Error::ForeignFolder)));
        assert!(matches!(confirm(config.path(), Path::new("/")), Err(Error::ForeignFolder)));
    }
}
