use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use mm_domain::ids::{LibraryId, RootId};
use mm_domain::library::{Library, LibraryKind, LibraryRoot};
use rusqlite::{Connection, named_params, params};

use crate::sql::{Json, json, path, path_text};
use crate::{Error, Result, Store};

impl Store {
    /// All libraries in the order they were created.
    pub fn libraries(&self) -> Result<Vec<Library>> {
        self.read(|tx| {
            let mut roots = roots_by_library(tx)?;
            let mut statement = tx.prepare_cached("SELECT * FROM libraries ORDER BY id")?;
            let libraries = statement.query_map([], |row| {
                let id = row.get("id")?;
                Ok(Library {
                    id: LibraryId(id),
                    name: row.get("name")?,
                    kind: json(row, "kind")?,
                    color: row.get("color")?,
                    icon: row.get("icon")?,
                    roots: roots.remove(&id).unwrap_or_default(),
                    metadata_language: row.get("metadata_language")?,
                    set_info_folder: row.get::<_, Option<String>>("set_info_folder")?.map(PathBuf::from),
                    profile: json(row, "profile")?,
                    rename_profile: row.get("rename_profile")?,
                })
            })?;
            Ok(libraries.collect::<rusqlite::Result<_>>()?)
        })
    }

    /// Creates or updates a library. A root keeps its items when its path changes and loses them, in the database only,
    /// when it is left out. An existing library of movies or shows can become a mixed one; other than
    /// that its kind never changes.
    ///
    /// # Errors
    /// [`Error::RootOverlaps`] when a root is used twice or lies in another one. Paths are compared as text, so the
    /// caller passes them in canonical form.
    pub fn save_library(&self, library: &Library) -> Result<LibraryId> {
        self.write(|tx| {
            let id = save_library_row(tx, library)?;
            let kept: HashSet<i64> = library.roots.iter().map(|root| root.id.0).collect();
            for old in root_ids(tx, id)? {
                if !kept.contains(&old) {
                    tx.execute("DELETE FROM library_roots WHERE id = ?1", [old])?;
                }
            }
            // Changed roots make room first, so two of them can swap their paths.
            tx.execute("UPDATE library_roots SET path = 'parked:' || id WHERE library_id = ?1", [id.0])?;
            for root in &library.roots {
                check_overlap(tx, root)?;
                let path = path_text(&root.path)?;
                let changed = tx.execute(
                    "UPDATE library_roots SET path = ?1 WHERE id = ?2 AND library_id = ?3",
                    params![path, root.id.0, id.0],
                )?;
                if changed == 0 {
                    tx.execute("INSERT INTO library_roots (library_id, path) VALUES (?1, ?2)", params![id.0, path])?;
                }
            }
            Ok(id)
        })
    }

    /// Forgets a library with all its items. Nothing on disk changes. Movie sets stay.
    pub fn remove_library(&self, id: LibraryId) -> Result<()> {
        self.write(|tx| {
            tx.execute("DELETE FROM libraries WHERE id = ?1", [id.0])?;
            Ok(())
        })
    }

    /// Remembers whether a scan could reach the folder.
    pub fn set_root_offline(&self, id: RootId, offline: bool) -> Result<()> {
        self.write(|tx| {
            tx.execute("UPDATE library_roots SET offline = ?1 WHERE id = ?2", params![offline, id.0])?;
            Ok(())
        })
    }

    pub fn offline_roots(&self) -> Result<HashSet<RootId>> {
        self.read(|tx| {
            let mut statement = tx.prepare_cached("SELECT id FROM library_roots WHERE offline")?;
            let ids = statement.query_map([], |row| row.get(0).map(RootId))?;
            Ok(ids.collect::<rusqlite::Result<_>>()?)
        })
    }
}

fn save_library_row(tx: &Connection, library: &Library) -> Result<LibraryId> {
    let set_info_folder = library.set_info_folder.as_deref().map(path_text).transpose()?;
    let values = named_params! {
        ":name": library.name,
        ":color": library.color,
        ":icon": library.icon,
        ":language": library.metadata_language,
        ":set_info_folder": set_info_folder,
        ":profile": library.profile.as_ref().map(Json),
        ":rename_profile": library.rename_profile,
    };
    let kind = Json(library.kind);
    if library.id == LibraryId::NEW {
        tx.execute(
            "INSERT INTO libraries (name, kind, color, icon, metadata_language, set_info_folder, profile, rename_profile)
             VALUES (:name, :kind, :color, :icon, :language, :set_info_folder, :profile, :rename_profile)",
            [values, named_params! { ":kind": kind }].concat().as_slice(),
        )?;
        return Ok(LibraryId(tx.last_insert_rowid()));
    }
    let changed = tx.execute(
        "UPDATE libraries SET name = :name, color = :color, icon = :icon, metadata_language = :language,
             kind = CASE WHEN :kind = :mixed AND kind <> '\"music\"' THEN :mixed ELSE kind END, set_info_folder = :set_info_folder, profile = :profile, rename_profile = :rename_profile
         WHERE id = :id",
        [values, named_params! { ":id": library.id.0, ":kind": kind, ":mixed": Json(LibraryKind::Mixed) }].concat().as_slice(),
    )?;
    if changed == 0 { Err(Error::LibraryNotFound(library.id)) } else { Ok(library.id) }
}

fn root_ids(tx: &Connection, library: LibraryId) -> Result<Vec<i64>> {
    let mut statement = tx.prepare_cached("SELECT id FROM library_roots WHERE library_id = ?1")?;
    let ids = statement.query_map([library.0], |row| row.get(0))?;
    Ok(ids.collect::<rusqlite::Result<_>>()?)
}

fn check_overlap(tx: &Connection, root: &LibraryRoot) -> Result<()> {
    let mut statement = tx.prepare_cached(
        "SELECT r.path, l.name FROM library_roots r JOIN libraries l ON l.id = r.library_id WHERE r.id <> ?1",
    )?;
    let others = statement.query_map([root.id.0], |row| Ok((path(row, "path")?, row.get("name")?)))?;
    for other in others {
        let (used, library) = other?;
        if root.path.starts_with(&used) || used.starts_with(&root.path) {
            return Err(Error::RootOverlaps { path: root.path.clone(), library });
        }
    }
    Ok(())
}

fn roots_by_library(tx: &Connection) -> Result<HashMap<i64, Vec<LibraryRoot>>> {
    let mut statement = tx.prepare_cached("SELECT library_id, id, path FROM library_roots ORDER BY id")?;
    let mut rows = statement.query([])?;
    let mut roots: HashMap<i64, Vec<LibraryRoot>> = HashMap::new();
    while let Some(row) = rows.next()? {
        let root = LibraryRoot { id: RootId(row.get("id")?), path: path(row, "path")? };
        roots.entry(row.get("library_id")?).or_default().push(root);
    }
    Ok(roots)
}
