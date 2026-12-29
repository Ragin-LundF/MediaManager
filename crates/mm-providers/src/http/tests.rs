use std::time::Instant;

use reqwest::header::HeaderValue;
use serde_json::Value;

use super::*;
use crate::test_support::{Reply, TestServer};

fn client(server: &TestServer) -> HttpClient {
    client_with(&server.url, Auth::None)
}

fn client_with(url: &str, auth: Auth) -> HttpClient {
    HttpClient::new(HttpConfig {
        base_url: url.to_owned(),
        auth,
        rate: RateLimit { concurrent: 4, requests: 100, per: Duration::from_secs(1) },
        first_backoff: Duration::from_millis(1),
        limit_text: None,
    })
}

async fn get(client: &HttpClient) -> Result<Value, ProviderError> {
    client.get("/a", &[]).await
}

#[tokio::test]
async fn server_errors_are_retried_a_few_times() {
    let recovers = TestServer::start(vec![Reply::status("/a", 503), Reply::status("/a", 500), Reply::ok("/a", "true")]);
    assert_eq!(get(&client(&recovers)).await, Ok(Value::Bool(true)));

    let broken = TestServer::start(vec![Reply::status("/a", 500)]);
    assert_eq!(get(&client(&broken)).await, Err(ProviderError::Unavailable));
    assert_eq!(broken.requests().len(), 4);
}

#[tokio::test]
async fn too_many_requests_wait_as_long_as_asked() {
    let server = TestServer::start(vec![Reply::status("/a", 429).header("Retry-After: 1"), Reply::ok("/a", "true")]);
    let begin = Instant::now();
    assert_eq!(get(&client(&server)).await, Ok(Value::Bool(true)));
    assert!(begin.elapsed() >= Duration::from_secs(1));

    let long = TestServer::start(vec![Reply::status("/a", 429).header("Retry-After: 3600")]);
    assert_eq!(get(&client(&long)).await, Err(ProviderError::RateLimited));
    assert_eq!(long.requests().len(), 1);
}

#[tokio::test]
async fn a_busy_server_gets_growing_pauses_whatever_short_one_it_names() {
    let server = TestServer::start(vec![Reply::status("/a", 503).header("Retry-After: 0")]);
    let config = HttpConfig {
        base_url: server.url.clone(),
        auth: Auth::None,
        rate: RateLimit { concurrent: 4, requests: 100, per: Duration::from_secs(1) },
        first_backoff: Duration::from_millis(60),
        limit_text: None,
    };
    let begin = Instant::now();
    assert_eq!(get(&HttpClient::new(config)).await, Err(ProviderError::Busy));
    assert!(begin.elapsed() >= Duration::from_millis(60 + 120 + 240));
}

#[tokio::test]
async fn a_key_in_the_address_is_not_sent_along_with_a_redirect() {
    let server = TestServer::start(vec![Reply::status("/a", 301).header("Location: /b"), Reply::ok("/b", "true")]);
    assert_eq!(get(&client_with(&server.url, Auth::Address)).await, Err(ProviderError::Unavailable));
    assert_eq!(server.requests().len(), 1);
}

#[tokio::test]
async fn final_answers_are_not_retried() {
    for (status, error) in [
        (400, ProviderError::NotFound),
        (401, ProviderError::RejectedKey),
        (404, ProviderError::NotFound),
        (403, ProviderError::Unavailable),
    ] {
        let server = TestServer::start(vec![Reply::status("/a", status)]);
        assert_eq!(get(&client(&server)).await, Err(error));
        assert_eq!(server.requests().len(), 1);
    }
}

#[tokio::test]
async fn unreadable_and_huge_answers_are_refused() {
    let html = TestServer::start(vec![Reply::ok("/a", "<html>")]);
    assert_eq!(get(&client(&html)).await, Err(ProviderError::InvalidAnswer));
    let huge = TestServer::start(vec![Reply::ok("/a", &" ".repeat(MAX_ANSWER_BYTES + 1))]);
    assert_eq!(get(&client(&huge)).await, Err(ProviderError::InvalidAnswer));
}

#[tokio::test]
async fn no_server_means_offline() {
    let free_port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    assert_eq!(get(&client_with(&format!("http://{free_port}"), Auth::None)).await, Err(ProviderError::Offline));
}

#[tokio::test]
async fn redirects_stay_on_the_host() {
    let server = TestServer::start(vec![Reply::status("/a", 301).header("Location: /b"), Reply::ok("/b", "true")]);
    assert_eq!(get(&client(&server)).await, Ok(Value::Bool(true)));

    let other = TestServer::start(vec![Reply::ok("/", "true")]);
    let location = format!("Location: {}/b", other.url);
    let server = TestServer::start(vec![Reply::status("/a", 301).header(&location)]);
    assert_eq!(get(&client(&server)).await, Err(ProviderError::Unavailable));
    assert_eq!(other.requests().len(), 0);
}

#[test]
fn retry_after_can_be_a_date() {
    let header = |value: &str| HeaderMap::from_iter([(RETRY_AFTER, HeaderValue::from_str(value).unwrap())]);
    assert_eq!(retry_after(&header("Wed, 21 Oct 2015 07:28:00 GMT")), Some(Duration::ZERO));
    let future = retry_after(&header("Wed, 21 Oct 2099 07:28:00 GMT"));
    assert!(future.is_some_and(|wait| wait > Duration::from_hours(24)));
    assert_eq!(retry_after(&header("soon")), None);
}
