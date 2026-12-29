use mm_domain::metadata::{ExternalId, Provider};

use crate::provider::{ScrapeLocale, SearchQuery};
pub use crate::test_server::{Reply, TestServer};

pub fn german() -> ScrapeLocale {
    ScrapeLocale::new("de", &mm_domain::settings::ScrapeSettings::default())
}

pub fn id(provider: Provider, value: &str) -> ExternalId {
    ExternalId { provider, value: value.to_owned() }
}

pub fn query(title: &str, year: u16) -> SearchQuery {
    SearchQuery { title: title.to_owned(), year: Some(year), runtime_minutes: None, ..SearchQuery::default() }
}
