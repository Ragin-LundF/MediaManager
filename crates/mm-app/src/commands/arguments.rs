//! What a program gets to know about a title: always variables of its environment, and arguments where the user put
//! placeholders.

use std::path::Path;

use mm_domain::commands::UserCommand;
use mm_domain::jobs::ErrorCode;

/// The placeholders with the variables that hold the same. `{path}` is the video of a movie and the folder of a show.
/// There is none for the title: it comes from the internet, and nobody knows all programs that take text for code.
const FACTS: [(&str, &str); 5] =
    [("path", "MM_PATH"), ("folder", "MM_FOLDER"), ("nfo", "MM_NFO"), ("title", "MM_TITLE"), ("year", "MM_YEAR")];

/// Of [`LAUNCHERS`], those that give everything after a script file to the script.
const INTERPRETERS: &[&str] = &[
    "sh",
    "bash",
    "zsh",
    "dash",
    "ksh",
    "mksh",
    "fish",
    "python",
    "pythonw",
    "pypy",
    "perl",
    "ruby",
    "node",
    "nodejs",
    "php",
    "lua",
    "luajit",
    "tclsh",
    "osascript",
    "rscript",
];

/// Programs that run text as code, or start the program that is in their arguments.
const LAUNCHERS: &[&str] = &[
    // Shells
    "sh",
    "bash",
    "zsh",
    "dash",
    "ksh",
    "mksh",
    "csh",
    "tcsh",
    "fish",
    "ash",
    "nu",
    "elvish",
    "xonsh",
    "busybox",
    "toybox",
    "cmd",
    "command",
    "powershell",
    "pwsh",
    "wscript",
    "cscript",
    "mshta",
    "rundll", // Languages
    "python",
    "pythonw",
    "pypy",
    "perl",
    "ruby",
    "irb",
    "node",
    "nodejs",
    "deno",
    "bun",
    "php",
    "lua",
    "luajit",
    "tclsh",
    "wish",
    "expect",
    "osascript",
    "swift",
    "java",
    "jshell",
    "groovy",
    "rscript",
    "r",
    "julia",
    "awk",
    "gawk",
    "mawk",
    "nawk",
    "sed",
    "gsed",
    "m4",
    "make",
    "gmake",
    "sqlite",
    "vi",
    "vim",
    "nvim",
    "ex",
    "ed",
    "emacs",
    "gdb",
    "lldb",
    // Launchers
    "env",
    "genv",
    "nice",
    "ionice",
    "taskpolicy",
    "nohup",
    "setsid",
    "sudo",
    "doas",
    "su",
    "xargs",
    "gxargs",
    "parallel",
    "find",
    "gfind",
    "fd",
    "time",
    "gtime",
    "timeout",
    "gtimeout",
    "stdbuf",
    "script",
    "caffeinate",
    "arch",
    "exec",
    "eval",
    "watch",
    "entr",
    "ssh",
    "screen",
    "tmux",
    "chroot",
    "flock",
    "unshare",
    "strace",
    "systemd-run",
    "launchctl",
    "open",
    "xdg-open",
    "npx",
    "npm",
    "uv",
    "uvx",
    "pipx",
    "docker",
    "podman",
];

/// Why a command cannot run on any title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandProblem {
    /// There is no program, or not its whole path.
    NoProgram,
    UnknownPlaceholder(String),
    /// Something else is in the argument with the placeholder.
    NotAlone(String),
    /// The program could run the names of titles as code.
    TitlesAsCode,
}

/// # Errors
/// What the user has to change first.
pub fn check(command: &UserCommand) -> Result<(), CommandProblem> {
    if !command.program.is_absolute() {
        return Err(CommandProblem::NoProgram);
    }
    let mut has_placeholder = false;
    for argument in &command.arguments {
        let Some(name) = placeholder(argument) else { continue };
        if name == "title" {
            return Err(CommandProblem::TitlesAsCode);
        }
        if !FACTS.iter().any(|(known, _)| *known == name) {
            return Err(CommandProblem::UnknownPlaceholder(name.to_owned()));
        }
        if argument.len() != name.len() + 2 {
            return Err(CommandProblem::NotAlone(name.to_owned()));
        }
        has_placeholder = true;
    }
    if has_placeholder && !keeps_titles_out_of_code(command) {
        return Err(CommandProblem::TitlesAsCode);
    }
    Ok(())
}

/// The names of files hold titles too, and nobody knows the options of all programs that run code. So an interpreter gets
/// them only when it starts with a script file, and no option comes after that; the other launchers never do.
fn keeps_titles_out_of_code(command: &UserCommand) -> bool {
    let Some((first, others)) = command.arguments.split_first() else { return true };
    // Also `--shell=bash` and `bash -c`.
    let names_launcher =
        |argument: &String| argument.split(['=', ' ', '\t', '\n']).any(|word| is_launcher(Path::new(word)));
    if !is_launcher(&command.program) && !command.arguments.iter().any(names_launcher) {
        return true;
    }
    let script = Path::new(first);
    is_named(&command.program, INTERPRETERS)
        && script.is_absolute()
        && script.is_file()
        && !is_launcher(script)
        && !others.iter().any(|argument| names_launcher(argument) || argument.starts_with('-') && argument != "--")
}

/// By its name, or by that of the file a link leads to.
fn is_launcher(program: &Path) -> bool {
    is_named(program, LAUNCHERS)
}

fn is_named(program: &Path, names: &[&str]) -> bool {
    let is_known = |program: &Path| {
        let name = program.file_stem().map_or_default(|name| name.to_string_lossy().to_lowercase());
        // python3, python3.12, bash-5.2
        let name = name.trim_end_matches(|sign: char| sign.is_ascii_digit() || matches!(sign, '.' | '-'));
        names.contains(&name)
    };
    is_known(program) || program.is_absolute() && program.canonicalize().is_ok_and(|program| is_known(&program))
}

/// The first word in braces. Braces around anything else are text.
fn placeholder(argument: &str) -> Option<&str> {
    argument.split('{').skip(1).find_map(|rest| {
        let (name, _) = rest.split_once('}')?;
        (!name.is_empty() && name.chars().all(|sign| sign.is_ascii_lowercase())).then_some(name)
    })
}

/// What is known about a title.
pub struct Facts {
    pub path: Option<String>,
    pub folder: Option<String>,
    pub nfo: Option<String>,
    pub title: String,
    pub year: Option<String>,
}

impl Facts {
    fn get(&self, name: &str) -> Option<&str> {
        match name {
            "path" => self.path.as_deref(),
            "folder" => self.folder.as_deref(),
            "nfo" => self.nfo.as_deref(),
            "title" => Some(&self.title),
            _ => self.year.as_deref(),
        }
    }

    /// Variables for the environment of the program; those without a value must not be there.
    pub fn variables(&self) -> [(&'static str, Option<&str>); 5] {
        FACTS.map(|(name, variable)| (variable, self.get(name)))
    }
}

/// The arguments for one title, as many as the user wrote. A title without a file that is needed is refused, and so is
/// one whose name would become an option; after an argument `--` the program takes nothing for an option.
pub fn fill(arguments: &[String], facts: &Facts) -> Result<Vec<String>, ErrorCode> {
    // Programs get arguments and variables that end at the first zero.
    if facts.variables().iter().any(|(_, fact)| fact.is_some_and(|fact| fact.contains('\0'))) {
        return Err(ErrorCode::InvalidData);
    }
    let mut is_after_separator = false;
    let mut filled = Vec::with_capacity(arguments.len());
    for argument in arguments {
        let text = match placeholder(argument) {
            Some("year") => facts.year.as_deref().unwrap_or_default(),
            Some(name) => facts.get(name).ok_or(ErrorCode::NotFound)?,
            None => argument,
        };
        if text.starts_with('-') && text != argument && !is_after_separator {
            return Err(ErrorCode::LooksLikeOption);
        }
        is_after_separator |= argument == "--";
        filled.push(text.to_owned());
    }
    Ok(filled)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn facts(title: &str) -> Facts {
        let (path, folder) = (Some("/films/a b/a.mkv".to_owned()), Some("/films/a b".to_owned()));
        Facts { path, folder, nfo: None, title: title.to_owned(), year: Some("1995".to_owned()) }
    }

    fn filled(arguments: &[&str], title: &str) -> Result<Vec<String>, ErrorCode> {
        fill(&arguments.iter().map(|argument| (*argument).to_owned()).collect::<Vec<_>>(), &facts(title))
    }

    fn checked(program: &str, arguments: &[&str]) -> Result<(), CommandProblem> {
        let arguments = arguments.iter().map(|argument| (*argument).to_owned()).collect();
        check(&UserCommand { program: program.into(), arguments, ..UserCommand::default() })
    }

    #[test]
    fn a_title_is_only_in_the_environment() {
        let title = "a; rm -rf ~ \"$(x)\" {path}\n--b";
        let arguments = filled(&["--name", "{path}", "{Not} {}", "", "{year}"], title).unwrap();
        assert_eq!(arguments, ["--name", "/films/a b/a.mkv", "{Not} {}", "", "1995"]);
        let facts = facts(title);
        let variables = facts.variables();
        assert!(variables.contains(&("MM_TITLE", Some(title))) && variables.contains(&("MM_NFO", None)));
        assert_eq!(checked("/tool", &["--", "{title}"]), Err(CommandProblem::TitlesAsCode));
        assert_eq!(filled(&["-x"], "a\0b"), Err(ErrorCode::InvalidData));
        assert_eq!(filled(&["{nfo}"], "Heat"), Err(ErrorCode::NotFound), "no empty path");
    }

    #[test]
    fn no_fact_becomes_an_option() {
        let facts = Facts { path: Some("-rf".to_owned()), ..facts("Heat") };
        let filled = |arguments: &[&str]| fill(&arguments.iter().map(ToString::to_string).collect::<Vec<_>>(), &facts);
        assert_eq!(filled(&["{path}"]), Err(ErrorCode::LooksLikeOption));
        assert_eq!(filled(&["{path}", "--"]), Err(ErrorCode::LooksLikeOption), "too late");
        assert_eq!(filled(&["--", "{path}"]).unwrap(), ["--", "-rf"]);
    }

    #[test]
    fn a_placeholder_is_a_whole_argument() {
        assert_eq!(checked("/tool", &["-c", "{path}"]), Ok(()));
        assert_eq!(checked("/tool", &["{Not} {} {1}"]), Ok(()));
        for argument in ["-x{path}", "{path} ", "--name={path}", "{path}{path}"] {
            assert_eq!(checked("/tool", &[argument]), Err(CommandProblem::NotAlone("path".to_owned())), "{argument}");
        }
        assert_eq!(checked("tool", &[]), Err(CommandProblem::NoProgram));
        assert_eq!(checked("/tool", &["{titel}"]), Err(CommandProblem::UnknownPlaceholder("titel".to_owned())));
    }

    #[test]
    fn titles_are_no_code() {
        let folder = tempfile::tempdir().unwrap();
        let file = |name: &str| {
            let path = folder.path().join(name);
            std::fs::write(&path, "").unwrap();
            path.to_str().unwrap().to_owned()
        };
        let (script, own_bash) = (&*file("a.sh"), &*file("bash"));
        let link = folder.path().join("harmless");
        std::os::unix::fs::symlink("/bin/bash", &link).unwrap();
        for (program, arguments) in [
            ("/bin/sh", &["-c", "{path}"][..]),
            ("/bin/bash", &["-lc", "{path}"]),
            ("/bin/bash", &["-c", "--", "{path}"]),
            ("/bin/bash", &["-c", "-x", "{path}"]),
            ("/bin/bash", &["--rcfile", script, "{path}"]),
            ("/bin/bash", &[script, "-c", "{path}"]),
            ("/bin/bash", &["{path}"]),
            ("/bin/bash", &["a.sh", "{path}"]),
            ("/bin/bash", &["/no/such/script.sh", "{path}"]),
            ("/bin/bash", &[own_bash, "{path}"]),
            (link.to_str().unwrap(), &["-c", "{path}"]),
            ("/usr/bin/env", &["bash", "-c", "{path}"]),
            ("/usr/bin/env", &["-S", "bash -c", "{path}"]),
            ("/opt/wrapper", &["/bin/bash", "-c", "{path}"]),
            ("/opt/wrapper", &["--shell=bash", "{path}"]),
            ("/usr/bin/find", &[script, "-exec", "/opt/x", "{path}"]),
            ("/usr/bin/nice", &["-n", "5", "sh", "-c", "{path}"]),
            ("/usr/bin/sudo", &["sh", "-c", "{path}"]),
            ("/usr/bin/xargs", &["sh", "-c", "{path}"]),
            ("/usr/bin/awk", &["{path}"]),
            ("/usr/bin/watch", &[script, "{path}"]),
            ("/usr/bin/sqlite3", &[script, "{path}"]),
            ("/usr/bin/make", &[script, "{path}"]),
            ("/usr/bin/vim", &[script, "{path}"]),
            ("/opt/bash-5.2", &["-c", "{path}"]),
            ("/usr/bin/python3.12", &["-c", "{path}"]),
            ("/usr/bin/osascript", &["-e", "{path}"]),
            ("/opt/pwsh.exe", &["-Comm", "{path}"]),
        ] {
            assert_eq!(checked(program, arguments), Err(CommandProblem::TitlesAsCode), "{program} {arguments:?}");
        }
        assert_eq!(checked("/bin/sh", &["-c", "echo \"$MM_TITLE\""]), Ok(()));
        assert_eq!(checked("/bin/sh", &[script, "{path}", "--", "{path}"]), Ok(()));
        assert_eq!(checked(script, &["--title", "{path}"]), Ok(()));
    }
}
