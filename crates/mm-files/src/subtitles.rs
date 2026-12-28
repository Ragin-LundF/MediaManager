//! Subtitles from the internet. What a server sends is untrusted.

use crate::images::{Guard, ImageDownloader, ImageError};

/// Subtitles of long movies have about 200 KB.
const MAX_BYTES: u64 = 5 * 1024 * 1024;

/// Loads subtitles, only through https and never from the home network.
#[derive(Debug, Clone)]
pub struct SubtitleDownloader(ImageDownloader);

impl SubtitleDownloader {
    /// # Errors
    /// The TLS setup of the system is broken.
    pub fn new() -> Result<Self, ImageError> {
        ImageDownloader::with_guard(Guard { allows_private: false, https_only: true }).map(Self)
    }

    /// Loads a `SubRip` file. Names that the server gives it do not count.
    ///
    /// # Errors
    /// The link is not allowed, the server fails, or the answer is no subtitle or too large.
    pub async fn download(&self, url: &str) -> Result<Vec<u8>, ImageError> {
        let bytes = self.0.bytes(url, MAX_BYTES).await?;
        if is_subrip(&bytes) { Ok(bytes) } else { Err(ImageError::Unreadable) }
    }
}

/// Whether it is a text with at least one line of times: `00:01:02,500 --> 00:01:04,000`. So it is no archive either.
fn is_subrip(bytes: &[u8]) -> bool {
    let is_time = |text: &str| {
        let text = text.trim();
        text.len() >= 8
            && text.contains(':')
            && text.bytes().all(|byte| byte.is_ascii_digit() || b":,.".contains(&byte))
    };
    !bytes.contains(&0)
        && bytes.split(|byte| *byte == b'\n').any(|line| {
            let line = String::from_utf8_lossy(line);
            // Behind the end there can be a position.
            let end = |rest: &str| rest.split_whitespace().next().is_some_and(is_time);
            line.split_once("-->").is_some_and(|(start, rest)| is_time(start) && end(rest))
        })
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    use super::*;

    const SUBTITLE: &[u8] = b"1\r\n00:00:01,000 --> 00:00:02,500\r\nHello.\r\n";

    /// Answers one request with these bytes.
    fn serve(head: &str, body: &[u8]) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let answer = [format!("HTTP/1.1 200 OK\r\nConnection: close\r\n{head}\r\n").as_bytes(), body].concat();
        std::thread::spawn(move || {
            let (mut connection, _) = listener.accept().unwrap();
            let _ = connection.read(&mut [0; 4096]);
            // The client hangs up when it has seen enough.
            let _ = connection.write_all(&answer);
        });
        url
    }

    async fn load(url: &str) -> Result<Vec<u8>, ImageError> {
        let guard = Guard { allows_private: true, https_only: false };
        SubtitleDownloader(ImageDownloader::with_guard(guard).unwrap()).download(url).await
    }

    #[tokio::test]
    async fn only_a_subtitle_is_taken() {
        assert_eq!(load(&serve("", SUBTITLE)).await.unwrap(), SUBTITLE);
        let zip = [b"PK\x03\x04\0\0", SUBTITLE].concat();
        for other in [&b"<html>a --> b</html>"[..], b"\x1f\x8b\x08 packed", &zip, b""] {
            assert!(matches!(load(&serve("", other)).await, Err(ImageError::Unreadable)), "{other:?}");
        }
    }

    #[tokio::test]
    async fn too_much_is_refused() {
        let long = [SUBTITLE, &vec![b'a'; 6 * 1024 * 1024]].concat();
        assert!(matches!(load(&serve("", &long)).await, Err(ImageError::TooLarge)));
    }

    #[tokio::test]
    async fn only_https_into_the_internet() {
        let downloader = SubtitleDownloader::new().unwrap();
        assert!(matches!(downloader.download("http://example.com/a.srt").await, Err(ImageError::InvalidUrl)));
        for url in ["https://127.0.0.1/", "https://192.168.1.1/", "https://localhost/"] {
            assert!(matches!(downloader.download(url).await, Err(ImageError::PrivateAddress)), "{url}");
        }
    }
}
