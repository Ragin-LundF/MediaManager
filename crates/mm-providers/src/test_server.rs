//! A small local HTTP server, so tests never use the network. Tests of other crates include this file.
#![allow(dead_code, clippy::unwrap_used, reason = "every crate uses its own part, and only in tests")]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone)]
pub struct Reply {
    /// Text the request target must start with.
    target: String,
    status: u16,
    header: String,
    body: String,
    delay: Duration,
}

impl Reply {
    pub fn ok(target: &str, body: &str) -> Self {
        Self {
            target: target.to_owned(),
            status: 200,
            header: String::new(),
            body: body.to_owned(),
            delay: Duration::ZERO,
        }
    }

    pub fn status(target: &str, status: u16) -> Self {
        Self { status, ..Self::ok(target, "") }
    }

    pub fn with_status(self, status: u16) -> Self {
        Self { status, ..self }
    }

    pub fn after(self, delay: Duration) -> Self {
        Self { delay, ..self }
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

    /// Every request so far: the target in the first line, then the headers and the body.
    pub fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }

    pub fn targets(&self) -> Vec<String> {
        self.requests().iter().map(|request| request.lines().next().unwrap_or_default().to_owned()).collect()
    }
}

fn answer(mut stream: &TcpStream, seen: &Mutex<Vec<String>>, replies: &Mutex<Vec<Reply>>) {
    let mut reader = BufReader::new(stream);
    let lines = reader.by_ref().lines().map_while(Result::ok).take_while(|line| !line.is_empty());
    let mut request = lines.collect::<Vec<_>>().join("\n");
    let length = request.lines().find_map(|line| line.strip_prefix("content-length: ")?.parse().ok());
    if let Some(length) = length {
        request.push('\n');
        let _ = reader.take(length).read_to_string(&mut request);
    }
    let Some(target) = request.split_whitespace().nth(1).map(str::to_owned) else {
        return;
    };
    seen.lock().unwrap().push(request.replacen("GET ", "", 1));
    let reply = next_reply(&mut replies.lock().unwrap(), &target);
    let Reply { status, header, body, delay, .. } = reply.unwrap_or_else(|| Reply::status("", 404));
    std::thread::sleep(delay);
    let head = format!("HTTP/1.1 {status} X\r\n{header}Content-Length: {}\r\nConnection: close\r\n\r\n", body.len());
    let _ = stream.write_all((head + &body).as_bytes());
}

fn next_reply(replies: &mut Vec<Reply>, target: &str) -> Option<Reply> {
    let index = replies.iter().position(|reply| target.starts_with(&reply.target))?;
    let is_last = !replies[index + 1..].iter().any(|other| other.target == replies[index].target);
    Some(if is_last { replies[index].clone() } else { replies.remove(index) })
}
