use std::error::Error;
use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::redirect::Policy;
use reqwest::{Client, Url};

use super::address::is_public;
use super::decode::{ImageKind, MAX_IMAGE_BYTES, inspect, read_image};
use super::error::ImageError;

const MAX_REDIRECTS: usize = 5;

/// Loads images from the internet. Links can come from foreign NFO files, so none may reach the home network.
#[derive(Debug, Clone)]
pub struct ImageDownloader {
    client: Client,
    guard: Guard,
}

/// Verified to be an image by its content.
#[derive(Debug, Clone)]
pub struct DownloadedImage {
    pub bytes: Vec<u8>,
    pub kind: ImageKind,
    pub width: u32,
    pub height: u32,
}

impl ImageDownloader {
    /// # Errors
    /// The TLS setup of the system is broken.
    pub fn new() -> Result<Self, ImageError> {
        Self::with_guard(Guard { allows_private: false, https_only: false })
    }

    pub(crate) fn with_guard(guard: Guard) -> Result<Self, ImageError> {
        let client = Client::builder()
            .user_agent("MediaManager")
            // A proxy would look up the names itself, past the guard.
            .no_proxy()
            .dns_resolver(Arc::new(guard))
            .redirect(redirects(guard))
            .connect_timeout(Duration::from_secs(10))
            .read_timeout(Duration::from_secs(20))
            .timeout(Duration::from_secs(120))
            .build()
            .map_err(network_error)?;
        Ok(Self { client, guard })
    }

    /// Loads an image completely into memory; [`crate::LibraryRoot::write`] stores it.
    ///
    /// # Errors
    /// The link is not allowed, the server fails, or the answer is no image or too large.
    pub async fn download(&self, url: &str) -> Result<DownloadedImage, ImageError> {
        DownloadedImage::from_bytes(self.bytes(url, MAX_IMAGE_BYTES).await?)
    }

    /// Whatever is behind the link, up to `max` bytes after unpacking.
    pub(crate) async fn bytes(&self, url: &str, max: u64) -> Result<Vec<u8>, ImageError> {
        let url = Url::parse(url).map_err(|_| ImageError::InvalidUrl)?;
        self.guard.check(&url).map_err(|blocked| match blocked {
            Blocked::Scheme => ImageError::InvalidUrl,
            Blocked::Private => ImageError::PrivateAddress,
        })?;
        let mut response = self.client.get(url).send().await.map_err(network_error)?;
        if !response.status().is_success() {
            return Err(ImageError::Status(response.status().as_u16()));
        }
        let expected = response.content_length().unwrap_or(0);
        if expected > max {
            return Err(ImageError::TooLarge);
        }
        let mut bytes = Vec::with_capacity(usize::try_from(expected).unwrap_or(0));
        while let Some(chunk) = response.chunk().await.map_err(network_error)? {
            if (bytes.len() + chunk.len()) as u64 > max {
                return Err(ImageError::TooLarge);
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok(bytes)
    }
}

impl DownloadedImage {
    /// Reads an image the user picked on this computer.
    ///
    /// # Errors
    /// The file cannot be read, or is no image or too large.
    pub fn read(path: &Path) -> Result<Self, ImageError> {
        Self::from_bytes(read_image(path)?)
    }

    /// # Errors
    /// It is no image, or a too large one.
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self, ImageError> {
        let (kind, width, height) = inspect(&bytes)?;
        Ok(Self { bytes, kind, width, height })
    }
}

fn redirects(guard: Guard) -> Policy {
    Policy::custom(move |attempt| {
        if attempt.previous().len() > MAX_REDIRECTS {
            return attempt.error("too many redirects");
        }
        match guard.check(attempt.url()) {
            Ok(()) => attempt.follow(),
            Err(blocked) => attempt.error(blocked),
        }
    })
}

fn network_error(error: reqwest::Error) -> ImageError {
    let mut source: Option<&(dyn Error + 'static)> = error.source();
    while let Some(cause) = source {
        match cause.downcast_ref::<Blocked>() {
            Some(Blocked::Private) => return ImageError::PrivateAddress,
            Some(Blocked::Scheme) => return ImageError::InvalidUrl,
            None => source = cause.source(),
        }
    }
    ImageError::Network(error.without_url().to_string())
}

#[derive(Debug, Clone, Copy, thiserror::Error)]
enum Blocked {
    #[error("scheme not allowed")]
    Scheme,
    #[error("private address")]
    Private,
}

/// Checks links and the addresses behind their names. The connection uses exactly the checked addresses.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Guard {
    /// For tests with a server on this machine.
    pub allows_private: bool,
    pub https_only: bool,
}

impl Guard {
    /// The resolver is not asked for links with an address instead of a name.
    fn check(self, url: &Url) -> Result<(), Blocked> {
        if url.scheme() != "https" && (self.https_only || url.scheme() != "http") {
            return Err(Blocked::Scheme);
        }
        let host = url.host_str().unwrap_or_default();
        match host.trim_matches(['[', ']']).parse::<IpAddr>() {
            Ok(address) if !self.allows(address) => Err(Blocked::Private),
            _ => Ok(()),
        }
    }

    fn allows(self, address: IpAddr) -> bool {
        self.allows_private || is_public(address)
    }
}

impl Resolve for Guard {
    fn resolve(&self, name: Name) -> Resolving {
        let guard = *self;
        Box::pin(async move {
            let host = name.as_str().to_owned();
            let found = tokio::task::spawn_blocking(move || (host, 0).to_socket_addrs()).await??;
            let addresses: Vec<SocketAddr> = found.filter(|address| guard.allows(address.ip())).collect();
            if addresses.is_empty() {
                return Err(Blocked::Private.into());
            }
            Ok(Box::new(addresses.into_iter()) as Addrs)
        })
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    use super::*;

    /// Answers every request with the same bytes; returns the address.
    fn serve(answer: Vec<u8>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/", listener.local_addr().unwrap());
        thread::spawn(move || {
            for connection in listener.incoming() {
                let mut connection = connection.unwrap();
                let _ = connection.read(&mut [0; 4096]);
                // The client hangs up when it has seen enough.
                let _ = connection.write_all(&answer);
            }
        });
        address
    }

    fn answer(head: &str, body: &[u8]) -> Vec<u8> {
        [format!("HTTP/1.1 {head}\r\nConnection: close\r\n\r\n").as_bytes(), body].concat()
    }

    fn png() -> Vec<u8> {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::RgbImage::new(20, 30).write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        bytes.into_inner()
    }

    async fn load(url: &str) -> Result<DownloadedImage, ImageError> {
        ImageDownloader::with_guard(Guard { allows_private: true, https_only: false }).unwrap().download(url).await
    }

    #[tokio::test]
    async fn the_content_decides_what_it_is() {
        let url = serve(answer("200 OK\r\nContent-Type: image/jpeg", &png()));
        let image = load(&url).await.unwrap();
        assert_eq!((image.kind, image.width, image.height), (ImageKind::Png, 20, 30));
        assert_eq!(image.bytes, png());

        let page = serve(answer("200 OK\r\nContent-Type: image/png", b"<html>not found</html>"));
        assert!(matches!(load(&page).await, Err(ImageError::Unreadable)));
    }

    #[tokio::test]
    async fn refuses_too_many_bytes_with_and_without_a_length() {
        let announced = serve(answer("200 OK\r\nContent-Length: 40000000", &[]));
        assert!(matches!(load(&announced).await, Err(ImageError::TooLarge)));

        let endless = serve(answer("200 OK", &vec![0; 31 * 1024 * 1024]));
        assert!(matches!(load(&endless).await, Err(ImageError::TooLarge)));
    }

    #[tokio::test]
    async fn a_cut_off_answer_is_an_error() {
        let url = serve(answer("200 OK\r\nContent-Length: 1000", &png()));
        assert!(matches!(load(&url).await, Err(ImageError::Network(_))));
    }

    #[tokio::test]
    async fn reports_the_status() {
        let url = serve(answer("404 Not Found", &[]));
        assert!(matches!(load(&url).await, Err(ImageError::Status(404))));
    }

    #[tokio::test]
    async fn redirects_only_to_http() {
        let url = serve(answer("302 Found\r\nLocation: ftp://example.com/a.png", &[]));
        assert!(matches!(load(&url).await, Err(ImageError::InvalidUrl)));
    }

    #[tokio::test]
    async fn never_reaches_the_home_network() {
        let downloader = ImageDownloader::new().unwrap();
        for url in
            ["http://127.0.0.1/a.png", "http://0x7f.1/", "http://[::1]/", "http://192.168.1.1/", "http://localhost/"]
        {
            assert!(matches!(downloader.download(url).await, Err(ImageError::PrivateAddress)), "{url}");
        }
        assert!(matches!(downloader.download("file:///etc/passwd").await, Err(ImageError::InvalidUrl)));
    }

    #[tokio::test]
    async fn a_redirect_to_the_home_network_is_blocked() {
        // Reaches the first server by its name, like a public one, and is then sent to a private address.
        let url = serve(answer("302 Found\r\nLocation: http://192.168.1.1/a.png", &[]));
        let guard = Guard { allows_private: false, https_only: false };
        let client = Client::builder().no_proxy().redirect(redirects(guard)).build().unwrap();
        let error = client.get(url).send().await.unwrap_err();
        assert!(matches!(network_error(error), ImageError::PrivateAddress));
    }
}
