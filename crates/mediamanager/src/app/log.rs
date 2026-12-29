//! The log in the data folder, for reports about problems. A thread of its own writes it, so nobody ever waits for the
//! disk. No event may hold a key or a URL.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::time::Duration;
use std::{panic, thread};

use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::writer::MakeWriterExt as _;

pub const FILE_NAME: &str = "mediamanager.log";
const OLD_FILE_NAME: &str = "mediamanager.old.log";
/// Of one file; there are two.
const LIMIT: u64 = 2 * 1024 * 1024;
/// Events that may wait for the disk. More are dropped.
const WAITING: usize = 1024;
const FLUSH_LIMIT: Duration = Duration::from_millis(500);

const LEVEL_VARIABLE: &str = "MEDIAMANAGER_LOG";
// One line for each odd tag, without the file it is in, helps nobody.
const LEVEL: &str = "warn,lofty=error,MediaManager=info,mm_app=info,mm_store=info";

static WRITER: OnceLock<LogWriter> = OnceLock::new();

/// Logs to a file in `folder` unless there is none, and to the terminal if that is not for the user. Call it once, at the
/// start.
pub fn start(folder: Option<PathBuf>, to_terminal: bool) {
    let filter = EnvFilter::try_from_env(LEVEL_VARIABLE).unwrap_or_else(|_| LEVEL.into());
    let subscriber = tracing_subscriber::fmt().with_env_filter(filter).with_ansi(false);
    let Some(folder) = folder else {
        subscriber.with_writer(io::stderr).init();
        return;
    };
    let writer = WRITER.get_or_init(|| LogWriter::new(RollingFile::new(folder, LIMIT)));
    let terminal = io::stderr.with_filter(move |_| to_terminal);
    subscriber.with_writer(terminal.and(|| writer.clone())).init();
    let print = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        print(info);
        let text = info.payload_as_str().unwrap_or_default();
        let place = info.location().map_or_default(ToString::to_string);
        tracing::error!(place, thread = thread::current().name().unwrap_or_default(), "panic: {text}");
        // The app may be about to end.
        flush();
    }));
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "the app starts");
}

/// Waits a moment until everything is written.
pub fn flush() {
    if let Some(writer) = WRITER.get() {
        writer.flush_within(FLUSH_LIMIT);
    }
}

enum Message {
    Event(Vec<u8>),
    /// Answered once all before it is written.
    Flush(SyncSender<()>),
}

#[derive(Clone)]
struct LogWriter(SyncSender<Message>);

impl LogWriter {
    fn new(file: RollingFile) -> Self {
        let (sender, receiver) = sync_channel(WAITING);
        // Without the thread nothing is written, which is no reason to stop the app.
        let _ = thread::Builder::new().name("log".to_owned()).spawn(move || write_all(&receiver, file));
        Self(sender)
    }

    fn flush_within(&self, limit: Duration) {
        let (sender, done) = sync_channel(1);
        if self.0.try_send(Message::Flush(sender)).is_ok() {
            let _ = done.recv_timeout(limit);
        }
    }
}

impl Write for LogWriter {
    /// Gets one event at a time.
    fn write(&mut self, event: &[u8]) -> io::Result<usize> {
        let _ = self.0.try_send(Message::Event(event.to_owned()));
        Ok(event.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn write_all(messages: &Receiver<Message>, mut file: RollingFile) {
    for message in messages {
        match message {
            // Where would an error go? The terminal has the event as well.
            Message::Event(event) => drop(file.write(&event)),
            Message::Flush(done) => drop(done.try_send(())),
        }
    }
}

/// Starts anew when it is full, and keeps the one before.
struct RollingFile {
    folder: PathBuf,
    limit: u64,
    /// With its size.
    open: Option<(File, u64)>,
}

impl RollingFile {
    fn new(folder: PathBuf, limit: u64) -> Self {
        Self { folder, limit, open: None }
    }

    fn write(&mut self, event: &[u8]) -> io::Result<()> {
        let length = event.len() as u64;
        if self.open.as_ref().is_some_and(|(_, size)| size + length > self.limit) {
            self.open = None;
        }
        if self.open.is_none() {
            self.open = Some(open(&self.folder, self.limit.saturating_sub(length))?);
        }
        if let Some((file, size)) = &mut self.open {
            file.write_all(event)?;
            *size += length;
        }
        Ok(())
    }
}

/// Continues the file unless it is larger than `room`.
fn open(folder: &Path, room: u64) -> io::Result<(File, u64)> {
    fs::create_dir_all(folder)?;
    let path = folder.join(FILE_NAME);
    let mut size = fs::metadata(&path).map_or(0, |file| file.len());
    if size > room {
        fs::rename(&path, folder.join(OLD_FILE_NAME))?;
        size = 0;
    }
    Ok((OpenOptions::new().create(true).append(true).open(path)?, size))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_file_makes_room_and_the_one_before_stays() {
        let folder = tempfile::tempdir().unwrap();
        let read = |name: &str| fs::read_to_string(folder.path().join("data").join(name)).unwrap_or_default();
        let file = || RollingFile::new(folder.path().join("data"), 10);
        let mut writer = LogWriter::new(file());
        for event in ["one\n", "two\n"] {
            writer.write_all(event.as_bytes()).unwrap();
        }
        writer.flush_within(Duration::from_secs(10));
        assert_eq!(read(FILE_NAME), "one\ntwo\n");

        // After a new start as well.
        let mut writer = LogWriter::new(file());
        for event in ["three\n", "four\n", "five\n"] {
            writer.write_all(event.as_bytes()).unwrap();
        }
        writer.flush_within(Duration::from_secs(10));
        assert_eq!((read(OLD_FILE_NAME).as_str(), read(FILE_NAME).as_str()), ("three\n", "four\nfive\n"));
    }

    /// The subscriber and the panic hook belong to the whole process, so the test has one of its own.
    #[test]
    fn a_panic_is_in_the_log() {
        const FOLDER: &str = "MEDIAMANAGER_TEST_LOG";
        if let Some(folder) = std::env::var_os(FOLDER) {
            start(Some(folder.into()), true);
            panic!("the reel is empty");
        }
        let folder = tempfile::tempdir().unwrap();
        let test = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "app::log::tests::a_panic_is_in_the_log"])
            .env(FOLDER, folder.path())
            .env_remove(LEVEL_VARIABLE)
            .output()
            .unwrap();
        assert!(!test.status.success());
        let log = fs::read_to_string(folder.path().join(FILE_NAME)).unwrap();
        assert!(log.contains("the app starts") && log.contains("panic: the reel is empty"), "{log}");
        assert!(log.contains("log.rs"), "{log}");
    }
}
