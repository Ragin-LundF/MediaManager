//! Files that name others by their paths, which nobody corrects: playlists, cue sheets and checksums.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use mm_domain::ids::RootId;
use mm_domain::library::Library;
use mm_domain::music::{is_list, letters_of};

/// Whether one lies in the folder of an album, also if the library has not seen it. What cannot be read counts as one.
pub fn has_list(library: &Library, root: RootId, folder: &Path) -> bool {
    fn look(folder: &Path) -> io::Result<bool> {
        for entry in fs::read_dir(folder)? {
            let entry = entry?;
            if is_list(&entry.file_name().to_string_lossy()) || entry.file_type()?.is_dir() && look(&entry.path())? {
                return Ok(true);
            }
        }
        Ok(false)
    }
    root_path(library, root).is_some_and(|root| look(&root.join(folder)).unwrap_or_else(|error| !is_away(&error)))
}

/// The [`letters_of`] all folders that some lists name; `None` when they cannot be read.
type Named = Option<Rc<HashSet<String>>>;

/// Which folders the lists above them name.
// shortcut: only lists above a folder count; look into all folders when users keep playlists for `../Artist/Album`.
pub struct Lists<'a> {
    library: &'a Library,
    /// By the folder the lists are in.
    named: RefCell<HashMap<(RootId, PathBuf), Named>>,
}

impl<'a> Lists<'a> {
    pub fn new(library: &'a Library) -> Self {
        Self { library, named: RefCell::default() }
    }

    /// Whether one from outside points into the folder.
    pub fn is_listed(&self, root: RootId, folder: &Path) -> bool {
        let name = folder.file_name().map_or_default(|name| letters_of(&name.to_string_lossy()));
        // A list can have more before the name, like `File1=`.
        folder.ancestors().skip(1).any(|around| {
            self.named_in(root, around).is_none_or(|named| named.iter().any(|named| named.ends_with(&name)))
        })
    }

    fn named_in(&self, root: RootId, folder: &Path) -> Named {
        let mut known = self.named.borrow_mut();
        let named = known.entry((root, folder.to_owned())).or_insert_with(|| {
            match read_all(&root_path(self.library, root)?.join(folder)) {
                Ok(named) => Some(Rc::new(named)),
                Err(error) => is_away(&error).then(Rc::default),
            }
        });
        named.clone()
    }
}

fn root_path(library: &Library, root: RootId) -> Option<&Path> {
    library.roots.iter().find(|known| known.id == root).map(|root| root.path.as_path())
}

/// A rename of what is not there does nothing.
fn is_away(error: &io::Error) -> bool {
    matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory)
}

fn read_all(folder: &Path) -> io::Result<HashSet<String>> {
    let mut named = HashSet::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name();
        // Those are big, and name only files beside them.
        let is_repair = Path::new(&name).extension().is_some_and(|ending| ending.eq_ignore_ascii_case("par2"));
        if is_list(&name.to_string_lossy()) && !is_repair && entry.file_type()?.is_file() {
            named.extend(folders_in(&fs::read(entry.path())?));
        }
    }
    Ok(named)
}

/// Every folder in the paths of a list, whatever its format is.
fn folders_in(list: &[u8]) -> HashSet<String> {
    let mut folders = HashSet::new();
    for bytes in [list, &without_percent(list)] {
        let text =
            str::from_utf8(bytes).map_or_else(|_| bytes.iter().copied().map(char::from).collect(), str::to_owned);
        for line in text.replace("&amp;", "&").lines() {
            if let Some((path, _)) = line.rsplit_once(['/', '\\']) {
                folders.extend(path.split(['/', '\\']).map(letters_of));
            }
        }
    }
    folders
}

/// `%20` as in an address.
fn without_percent(text: &[u8]) -> Vec<u8> {
    let mut plain = Vec::with_capacity(text.len());
    let mut rest = text;
    while let Some((first, after)) = rest.split_first() {
        let code = (*first == b'%').then(|| str::from_utf8(after.get(..2)?).ok()).flatten();
        let code = code.filter(|code| code.bytes().all(|digit| digit.is_ascii_hexdigit()));
        let byte = code.and_then(|code| u8::from_str_radix(code, 16).ok());
        plain.push(byte.unwrap_or(*first));
        rest = if byte.is_some() { &after[2..] } else { after };
    }
    plain
}
