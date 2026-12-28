//! What the arguments of a call ask for. Pure.

use std::ffi::OsString;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Work {
    Scan,
    Match,
    Rename,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Request {
    pub work: Work,
    /// Names; empty for all.
    pub libraries: Vec<String>,
    /// Otherwise nothing changes, and what would is listed.
    pub write: bool,
    /// Also move unwanted files to the Trash.
    pub trash: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Call {
    Help,
    Version,
    Work(Request),
    /// Opens a window with the offline library in this folder.
    Offline(PathBuf),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Wrong {
    Unknown(String),
    NoCommand,
    /// Neither a name nor `--all`, or both.
    NoLibrary,
    NameMissing,
    FolderMissing,
    ScanWritesNothing,
    OnlyRenameTrashes,
}

/// What macOS and Xcode tell an app with a window.
const OF_SYSTEM: [&str; 3] = ["-psn_", "-Apple", "-NS"];

/// `None` when nothing is asked for, or something of the system: then the window opens.
pub fn parse(arguments: impl IntoIterator<Item = OsString>) -> Option<Result<Call, Wrong>> {
    let mut arguments = arguments.into_iter().peekable();
    if arguments.next_if(|first| first == "--offline").is_some() {
        let folder = arguments.next().filter(|folder| !folder.is_empty());
        let rest = arguments.next().map(|rest| Wrong::Unknown(rest.to_string_lossy().into_owned()));
        let folder = folder.ok_or(Wrong::FolderMissing);
        return Some(rest.map_or(folder.map(|folder| Call::Offline(folder.into())), Err));
    }
    let mut arguments = arguments.map(|argument| argument.to_string_lossy().into_owned()).peekable();
    let first = arguments.peek()?;
    (!OF_SYSTEM.iter().any(|start| first.starts_with(start))).then(|| call(arguments))
}

fn call(mut arguments: impl Iterator<Item = String>) -> Result<Call, Wrong> {
    let (mut work, mut libraries) = (None, Vec::new());
    let (mut all, mut write, mut trash) = (false, false, false);
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "-h" | "--help" | "help" => return Ok(Call::Help),
            "-V" | "--version" => return Ok(Call::Version),
            "scan" if work.is_none() => work = Some(Work::Scan),
            "match" if work.is_none() => work = Some(Work::Match),
            "rename" if work.is_none() => work = Some(Work::Rename),
            "--all" => all = true,
            "--write" => write = true,
            "--trash" => trash = true,
            "--library" => match arguments.next() {
                Some(name) if !name.starts_with("--") => libraries.push(name),
                _ => return Err(Wrong::NameMissing),
            },
            other => match other.strip_prefix("--library=") {
                Some(name) => libraries.push(name.to_owned()),
                None => return Err(Wrong::Unknown(argument)),
            },
        }
    }
    let work = work.ok_or(Wrong::NoCommand)?;
    if all != libraries.is_empty() {
        return Err(Wrong::NoLibrary);
    }
    if write && work == Work::Scan {
        return Err(Wrong::ScanWritesNothing);
    }
    if trash && work != Work::Rename {
        return Err(Wrong::OnlyRenameTrashes);
    }
    Ok(Call::Work(Request { work, libraries, write, trash }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(line: &str) -> Option<Result<Call, Wrong>> {
        parse(line.split_whitespace().map(OsString::from))
    }

    #[test]
    fn nothing_is_written_unless_the_call_says_so() {
        let request = |work, libraries: &[&str], write| {
            let libraries = libraries.iter().map(|name| (*name).to_owned()).collect();
            Some(Ok(Call::Work(Request { work, libraries, write, trash: false })))
        };
        assert_eq!(parsed("scan --all"), request(Work::Scan, &[], false));
        assert_eq!(parsed("match --library A --library=B"), request(Work::Match, &["A", "B"], false));
        assert_eq!(parsed("rename --all"), request(Work::Rename, &[], false));
        assert_eq!(parsed("--write --all rename"), request(Work::Rename, &[], true));
    }

    #[test]
    fn a_wrong_call_does_nothing() {
        for (line, wrong) in [
            ("scan", Wrong::NoLibrary),
            ("scan --all --library A", Wrong::NoLibrary),
            ("--all", Wrong::NoCommand),
            ("rename --library", Wrong::NameMissing),
            ("rename --library --write", Wrong::NameMissing),
            ("rename --all --wirte", Wrong::Unknown("--wirte".to_owned())),
            ("rename --all scan", Wrong::Unknown("scan".to_owned())),
            ("scan --all --write", Wrong::ScanWritesNothing),
            ("match --all --write --trash", Wrong::OnlyRenameTrashes),
            ("-x", Wrong::Unknown("-x".to_owned())),
            ("-write rename --all", Wrong::Unknown("-write".to_owned())),
            ("-", Wrong::Unknown("-".to_owned())),
        ] {
            assert_eq!(parsed(line), Some(Err(wrong)), "{line}");
        }
        assert_eq!(parsed("--offline"), Some(Err(Wrong::FolderMissing)));
        assert_eq!(parsed("--offline /a b"), Some(Err(Wrong::Unknown("b".to_owned()))));
        assert_eq!(parsed("rename --all --write --help"), Some(Ok(Call::Help)));
    }

    #[cfg(unix)]
    #[test]
    fn the_folder_of_an_offline_library_can_have_any_name() {
        use std::os::unix::ffi::OsStringExt as _;
        let folder = OsString::from_vec(b"/Volumes/Stick \xff".to_vec());
        let call = parse(["--offline".into(), folder.clone()]);
        assert_eq!(call, Some(Ok(Call::Offline(folder.into()))));
    }

    #[test]
    fn a_start_from_the_finder_opens_the_window() {
        assert_eq!(parsed(""), None);
        assert_eq!(parsed("-psn_0_989382"), None);
        assert_eq!(parsed("-AppleLanguages (de)"), None);
        assert_eq!(parsed("-NSDocumentRevisionsDebugMode YES"), None);
    }
}
