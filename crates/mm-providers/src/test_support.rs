//! A small local HTTP server, so tests never use the network.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

use mm_domain::metadata::{ExternalId, Provider};

use crate::provider::{ScrapeLocale, SearchQuery};

#[derive(Clone)]
pub struct Reply {
    /// Text the request target must start with.
    target: String,
    status: u16,
    header: String,
    body: String,
}

impl Reply {
    pub fn ok(target: &str, body: &str) -> Self {
        Self { target: target.to_owned(), status: 200, header: String::new(), body: body.to_owned() }
    }

    pub fn status(target: &str, status: u16) -> Self {
        Self { status, ..Self::ok(target, "") }
    }

    /// Adds a header, e.g. "Retry-After: 1".
    pub fn header(self, header: &str) -> Self {
        Self { header: format!("{header}\r\n"), ..self }
    }
}

pub struct TestServer {
    pub url: String,
    requests: Arc<Mutex<Vec<String>>>,
}

impl TestServer {
    /// Answers with the first unused reply for a target; the last one for a target is used again and again.
    pub fn start(replies: Vec<Reply>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let (seen, replies) = (Arc::clone(&requests), Arc::new(Mutex::new(replies)));
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (seen, replies) = (Arc::clone(&seen), Arc::clone(&replies));
                std::thread::spawn(move || answer(&stream, &seen, &replies));
            }
        });
        Self { url, requests }
    }

    /// Every request so far: the target in the first line, then the headers.
    pub fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }

    pub fn targets(&self) -> Vec<String> {
        self.requests().iter().map(|request| request.lines().next().unwrap_or_default().to_owned()).collect()
    }
}

fn answer(mut stream: &TcpStream, seen: &Mutex<Vec<String>>, replies: &Mutex<Vec<Reply>>) {
    let lines = BufReader::new(stream).lines().map_while(Result::ok).take_while(|line| !line.is_empty());
    let request = lines.collect::<Vec<_>>().join("\n");
    let Some(target) = request.split_whitespace().nth(1).map(str::to_owned) else {
        return;
    };
    seen.lock().unwrap().push(request.replacen("GET ", "", 1));
    let reply = next_reply(&mut replies.lock().unwrap(), &target);
    let Reply { status, header, body, .. } = reply.unwrap_or_else(|| Reply::status("", 404));
    let head = format!("HTTP/1.1 {status} X\r\n{header}Content-Length: {}\r\nConnection: close\r\n\r\n", body.len());
    let _ = stream.write_all((head + &body).as_bytes());
}

fn next_reply(replies: &mut Vec<Reply>, target: &str) -> Option<Reply> {
    let index = replies.iter().position(|reply| target.starts_with(&reply.target))?;
    let is_last = !replies[index + 1..].iter().any(|other| other.target == replies[index].target);
    Some(if is_last { replies[index].clone() } else { replies.remove(index) })
}

pub fn german() -> ScrapeLocale {
    ScrapeLocale::new("de", &mm_domain::settings::ScrapeSettings::default())
}

pub fn id(provider: Provider, value: &str) -> ExternalId {
    ExternalId { provider, value: value.to_owned() }
}

pub fn query(title: &str, year: u16) -> SearchQuery {
    SearchQuery { title: title.to_owned(), year: Some(year), runtime_minutes: None }
}
