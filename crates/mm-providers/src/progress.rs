//! What a search does right now, for somebody who waits for it.
//!
//! The listener belongs to the running task, so that the sources need not hand it through all their calls.

use std::sync::Arc;

use mm_domain::metadata::Provider;
use mm_domain::scraped::SearchResult;

#[derive(Debug, Clone, PartialEq)]
pub enum SearchStep {
    /// This source is asked now. The steps after it are about this one.
    Searching(Provider),
    /// These can be chosen already; the answer has more about them. They come after those of an earlier step.
    Results(Vec<SearchResult>),
    /// So many titles could be it, and their tracks are looked at.
    Comparing(usize),
    /// The source is overloaded and is asked again in a moment.
    Pausing,
    /// It answers again.
    Resumed,
    Found(usize),
    Failed,
    /// The titles are known, their pictures are not.
    Pictures,
}

pub type SearchListener = Arc<dyn Fn(SearchStep) + Send + Sync>;

tokio::task_local! {
    static LISTENER: SearchListener;
}

/// Tells `listener` what the futures do that `work` waits for on this thread.
pub fn listen<T>(listener: SearchListener, work: impl FnOnce() -> T) -> T {
    LISTENER.sync_scope(listener, work)
}

/// Lost when nobody listens.
pub fn report(step: SearchStep) {
    let _ = LISTENER.try_with(|listener| listener(step));
}
