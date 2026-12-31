//! Technical data of videos through ffprobe, tags and technical data of audio files.
//!
//! The API blocks; call it from a worker thread.

mod disc;
mod ending;
mod error;
mod find;
mod map;
mod run;
mod tags;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use mm_domain::streams::{HdrFormat, MediaInfo};

pub use ending::{Ending, ending};
pub use error::ProbeError;
pub use find::{find_program, program_folders};
pub use tags::{Picture, PictureKind, TagError, read_pictures, read_tags};

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_OUTPUT_BYTES: usize = 8 * 1024 * 1024;

/// A located ffprobe program.
#[derive(Debug, Clone)]
pub struct Ffprobe {
    program: PathBuf,
    timeout: Duration,
}

impl Ffprobe {
    /// Takes the configured program, else searches `PATH` and the usual install folders.
    ///
    /// # Errors
    /// [`ProbeError::NotFound`] if there is no executable; a configured path that does not work is not replaced.
    pub fn locate(configured: Option<&Path>) -> Result<Self, ProbeError> {
        let program = find_program("ffprobe", configured).ok_or(ProbeError::NotFound)?;
        Ok(Self { program, timeout: DEFAULT_TIMEOUT })
    }

    /// Limit for one ffprobe run; 30 seconds if not set.
    #[must_use]
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    #[must_use]
    pub fn program(&self) -> &Path {
        &self.program
    }

    /// Reads a video file, or a disc folder (`VIDEO_TS`, `BDMV`, `HVDVD_TS`) through its main title. Discs get no
    /// duration. Setting `cancel` kills the running process.
    ///
    /// # Errors
    /// See [`ProbeError`]. Missing or odd values in the answer are not errors.
    pub fn probe(&self, path: &Path, cancel: &AtomicBool) -> Result<MediaInfo, ProbeError> {
        let is_disc = std::fs::metadata(path)?.is_dir();
        let file = if is_disc { disc::main_title(path)? } else { path.to_path_buf() };
        // Absolute, with the `file:` protocol: a name can then neither look like an option nor like a URL.
        let mut input = OsString::from("file:");
        input.push(std::path::absolute(&file)?);

        let json = self.run(&["-show_format".into(), "-show_streams".into()], &input, cancel)?;
        let mut probed = map::media_info(&json, &file)?;

        // HDR10+ is only visible in the frames, and only exists on top of HDR10.
        if let Some(video) = probed.info.video.as_mut().filter(|video| video.hdr.contains(&HdrFormat::Hdr10)) {
            let args = ["-select_streams", &probed.video_index.to_string(), "-read_intervals", "%+#1"];
            let frame_args = ["-show_frames", "-show_entries", "frame=side_data_list"];
            let args: Vec<OsString> = args.iter().chain(&frame_args).map(OsString::from).collect();
            match self.run(&args, &input, cancel) {
                Ok(frames) if map::has_hdr10_plus(&frames) => video.hdr.push(HdrFormat::Hdr10Plus),
                Err(ProbeError::Cancelled) => return Err(ProbeError::Cancelled),
                Err(error) => tracing::debug!(%error, "cannot look for HDR10+"),
                Ok(_) => {}
            }
        }
        if is_disc {
            probed.info.duration_secs = None;
        }
        Ok(probed.info)
    }

    fn run(&self, what: &[OsString], input: &OsString, cancel: &AtomicBool) -> Result<Vec<u8>, ProbeError> {
        let mut command = std::process::Command::new(&self.program);
        // A playlist disguised as a video must not make ffprobe open network addresses.
        command.args(["-v", "error", "-show_error", "-of", "json", "-protocol_whitelist", "file"]);
        command.args(what).arg("-i").arg(input);
        let (status, answer) = run::capture(command, self.timeout, MAX_OUTPUT_BYTES, cancel)?;
        if status.success() {
            Ok(answer)
        } else if map::is_invalid_data(&answer) {
            Err(ProbeError::Damaged)
        } else {
            Err(ProbeError::Failed(status))
        }
    }
}
