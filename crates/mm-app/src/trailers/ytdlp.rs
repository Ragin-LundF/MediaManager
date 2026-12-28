//! Runs the `yt-dlp` that the user has installed. The app never installs or updates it.

use std::fs::{self, File};
use std::io::{self, BufRead as _, BufReader, Read as _};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use mm_domain::settings::TrailerSettings;
use mm_probe::{find_program, program_folders};

use crate::process::Running;

const POLL: Duration = Duration::from_millis(100);
/// How long it may tidy up before it is killed.
const GRACE: Duration = Duration::from_secs(1);
/// The most it may say about its progress.
const MAX_OUTPUT: u64 = 16 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    Cancelled,
    /// The video is gone or not for this country, too large, too slow, or `yt-dlp` is too old for the site.
    Failed,
}

pub struct YtDlp {
    program: PathBuf,
    max_height: u16,
    pub time_limit: Duration,
    /// Picture and sound together. While they are merged, the folder holds twice as much.
    pub max_bytes: u64,
}

impl YtDlp {
    /// `None` when it is not installed.
    pub fn locate(settings: &TrailerSettings) -> Option<Self> {
        Some(Self {
            program: find_program("yt-dlp", settings.ytdlp_path.as_deref())?,
            max_height: settings.max_height,
            time_limit: Duration::from_mins(15),
            max_bytes: 1024 * 1024 * 1024,
        })
    }

    /// Loads one video as MP4 into `folder`, which must be empty and of the app. `link` is one of
    /// [`super::links::watch_link`]. `progress` gets percents, for the picture and the sound one after the other.
    pub fn load(
        &self,
        link: &str,
        folder: &Path,
        cancel: &AtomicBool,
        progress: impl Fn(u8),
    ) -> Result<PathBuf, Failure> {
        let log = folder.join("log.txt");
        let mut running = self.start(link, folder, &log).map_err(|error| {
            tracing::warn!(%error, "yt-dlp cannot be started");
            Failure::Failed
        })?;
        let percent = Arc::new(AtomicU8::new(0));
        if let Some(output) = running.child.stdout.take() {
            let percent = Arc::clone(&percent);
            thread::spawn(move || {
                for line in BufReader::new(output.take(MAX_OUTPUT)).lines().map_while(Result::ok) {
                    if let Some(now) = line.trim().split(['.', '%']).next().and_then(|number| number.parse().ok()) {
                        percent.store(now, Ordering::Relaxed);
                    }
                }
            });
        }
        let (start, mut shown) = (Instant::now(), 0);
        while !running.has_ended() {
            thread::sleep(POLL);
            if cancel.load(Ordering::Relaxed) {
                return Err(Failure::Cancelled);
            }
            if start.elapsed() > self.time_limit || size_of(folder) > self.max_bytes {
                tracing::warn!(link, "the trailer is too large or takes too long");
                return Err(Failure::Failed);
            }
            let now = percent.load(Ordering::Relaxed);
            if now != shown {
                shown = now;
                progress(now);
            }
        }
        let status = running.end();
        let video = folder.join("trailer.mp4");
        if status.as_ref().is_ok_and(ExitStatus::success) && self.is_video(&video) {
            return Ok(video);
        }
        let mut reason = String::new();
        // Shortened, and not always text.
        let _ = File::open(&log).and_then(|log| log.take(2000).read_to_string(&mut reason));
        tracing::warn!(?status, link, reason, "yt-dlp did not load the trailer");
        Err(Failure::Failed)
    }

    /// Whether this is an MP4 file of the size that is allowed, and no link to another place.
    fn is_video(&self, path: &Path) -> bool {
        let mut start = [0; 8];
        path.symlink_metadata().is_ok_and(|file| file.is_file() && file.len() <= self.max_bytes)
            && File::open(path).and_then(|mut file| file.read_exact(&mut start)).is_ok()
            && start[4..] == *b"ftyp"
    }

    fn start(&self, link: &str, folder: &Path, log: &Path) -> io::Result<Running> {
        let height = self.max_height;
        // Every media server and every browser plays MP4 with H.264 and AAC.
        let format = format!(
            "bv*[ext=mp4][height<={height}]+ba[ext=m4a]/b[ext=mp4][height<={height}]/bv*[ext=mp4]+ba[ext=m4a]/b[ext=mp4]"
        );
        let mut command = Command::new(&self.program);
        command
            // The settings of the user could run commands or choose other names.
            .args(["--ignore-config", "--no-exec", "--no-cookies", "--no-cookies-from-browser", "--no-cache-dir"])
            .args(["--use-extractors", "youtube,vimeo", "--no-playlist"])
            .args(["--quiet", "--progress", "--newline"])
            .args(["--progress-template", "download:%(progress._percent_str)s"])
            .args(["--max-filesize", &self.max_bytes.to_string(), "--socket-timeout", "20", "--retries", "3"])
            .args(["--format", &format, "--format-sort", "vcodec:h264,acodec:aac"])
            .args(["--merge-output-format", "mp4", "--output", "trailer.%(ext)s"])
            .args(["--", link])
            // Plugins are programs of others, and `--ignore-config` does not stop them.
            .env("YTDLP_NO_PLUGINS", "1")
            .current_dir(folder)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(File::create(log)?);
        // It needs `ffmpeg` and `deno`, and an app gets a short search path from macOS.
        if let Ok(path) = std::env::join_paths(program_folders()) {
            command.env("PATH", path);
        }
        Running::start(&mut command, GRACE)
    }
}

/// The parts of a video, or what is made of them if that is more: for a moment, both are there.
fn size_of(folder: &Path) -> u64 {
    let files = fs::read_dir(folder).into_iter().flatten().flatten();
    let (mut parts, mut others) = (0, 0);
    for file in files {
        // `trailer.f137.mp4`
        let is_part = file.file_name().to_string_lossy().starts_with("trailer.f");
        *(if is_part { &mut parts } else { &mut others }) += file.metadata().map_or(0, |file| file.len());
    }
    parts.max(others)
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used, reason = "helpers may panic too")]
mod tests {
    use std::os::unix::fs::PermissionsExt as _;

    use tempfile::TempDir;

    use super::*;

    const LINK: &str = "https://www.youtube.com/watch?v=eog-IG53_is";

    /// A `yt-dlp` that does this, and the folder it is in.
    fn tool(script: &str) -> (TempDir, YtDlp, PathBuf) {
        let folder = tempfile::tempdir().unwrap();
        let program = folder.path().join("yt-dlp");
        fs::write(&program, format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        let output = folder.path().join("output");
        fs::create_dir(&output).unwrap();
        let settings = TrailerSettings { ytdlp_path: Some(program), ..TrailerSettings::default() };
        (folder, YtDlp::locate(&settings).unwrap(), output)
    }

    fn run(tool: &YtDlp, output: &Path) -> Result<PathBuf, Failure> {
        tool.load(LINK, output, &AtomicBool::new(false), |_| {})
    }

    /// Waits until this process is gone.
    fn is_gone(pid: &str) -> bool {
        let is_there =
            || Command::new("/bin/ps").args(["-p", pid.trim()]).stdout(Stdio::null()).status().unwrap().success();
        (0..500).any(|_| {
            thread::sleep(Duration::from_millis(10));
            !is_there()
        })
    }

    #[test]
    fn it_gets_a_safe_list_of_arguments_and_the_link_at_the_end() {
        let (_folder, tool, output) = tool(
            "printf '%s\\n' \"$@\" > args\necho \"plugins $YTDLP_NO_PLUGINS\" >> args\necho '  7.5%'\nprintf '0000ftypmp42' > trailer.mp4",
        );
        assert_eq!(run(&tool, &output), Ok(output.join("trailer.mp4")));
        let args = fs::read_to_string(output.join("args")).unwrap();
        let args: Vec<&str> = args.lines().collect();
        assert_eq!(args[args.len() - 3..], ["--", LINK, "plugins 1"]);
        for needed in ["--ignore-config", "--no-exec", "--no-playlist", "--max-filesize", "--use-extractors"] {
            assert!(args.contains(&needed), "{needed}");
        }
    }

    #[test]
    fn success_without_a_video_and_failures_are_failures() {
        let scripts = [
            "exit 0",
            ": > trailer.mp4",
            "printf '0000ftypmp42' > trailer.mp4; echo gone >&2; exit 1",
            "echo '<html>Sorry</html>' > trailer.mp4",
            "printf '0000ftypmp42' > other; ln -s other trailer.mp4",
        ];
        for script in scripts {
            let (_folder, tool, output) = tool(script);
            assert_eq!(run(&tool, &output), Err(Failure::Failed), "{script}");
        }
    }

    #[test]
    fn a_cancel_ends_it_with_what_it_has_started() {
        let (_folder, tool, output) =
            tool("sleep 600 &\necho $! > helper.tmp; mv helper.tmp helper; echo '3.0%'; wait");
        let (cancel, helper) = (AtomicBool::new(false), output.join("helper"));
        let result = tool.load(LINK, &output, &cancel, |percent| {
            assert_eq!(percent, 3);
            cancel.store(true, Ordering::Relaxed);
        });
        assert_eq!(result, Err(Failure::Cancelled));
        assert!(is_gone(&fs::read_to_string(helper).unwrap()));
    }

    #[test]
    fn helpers_never_outlive_it() {
        let helper = "(trap '' TERM; echo > ready; sleep 600) >/dev/null 2>&1 &\necho $! > helper\n\
                      while [ ! -e ready ]; do sleep 0.01; done\n";
        for (end, expected) in [("kill -9 $$", false), ("printf '0000ftypmp42' > trailer.mp4", true)] {
            let (_folder, tool, output) = tool(&format!("{helper}{end}"));
            assert_eq!(run(&tool, &output).is_ok(), expected);
            assert!(is_gone(&fs::read_to_string(output.join("helper")).unwrap()), "{end}");
        }
        // The program obeys, and its helper does not.
        let (_folder, mut slow, output) = tool(&format!("{helper}wait"));
        slow.time_limit = Duration::from_secs(1);
        assert_eq!(run(&slow, &output), Err(Failure::Failed));
        assert!(is_gone(&fs::read_to_string(output.join("helper")).unwrap()));
    }

    #[test]
    fn parts_and_what_is_made_of_them_do_not_count_together() {
        let (_folder, mut tool, output) = tool(
            "printf '%600s' x > trailer.f1.mp4\nprintf '%200s' x > trailer.f2.m4a\nprintf '0000ftyp%800s' x > trailer.mp4\n\
             sleep 0.4",
        );
        tool.max_bytes = 1000;
        assert_eq!(run(&tool, &output), Ok(output.join("trailer.mp4")));
        tool.max_bytes = 700;
        assert_eq!(run(&tool, &output), Err(Failure::Failed));
    }

    #[test]
    fn it_may_not_take_too_much_or_too_long() {
        let (_folder, mut slow, output) = tool("exec sleep 600");
        slow.time_limit = Duration::from_millis(200);
        assert_eq!(run(&slow, &output), Err(Failure::Failed));

        let (_folder, mut large, output) = tool("printf '%2000s' x > trailer.mp4; exec sleep 600");
        large.max_bytes = 1000;
        assert_eq!(run(&large, &output), Err(Failure::Failed));
    }

    #[test]
    fn a_wrong_path_is_not_replaced() {
        let settings = TrailerSettings { ytdlp_path: Some(PathBuf::from("/no/yt-dlp")), ..TrailerSettings::default() };
        assert!(YtDlp::locate(&settings).is_none());
    }
}
