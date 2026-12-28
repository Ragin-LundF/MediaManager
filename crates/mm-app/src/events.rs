use async_channel::Sender;
use mm_domain::ids::LibraryId;

use crate::jobs::JobStatus;

/// What the UI should look at again. Events of a job come at most five times a second.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppEvent {
    /// A job was added, went on or ended.
    Job(JobStatus),
    /// Items of the library are new or different.
    ItemsChanged(LibraryId),
    /// A library was added, changed or removed, or one of its folders went offline or came back.
    LibrariesChanged,
}

#[derive(Debug, Clone)]
pub(crate) struct Events(pub Sender<AppEvent>);

impl Events {
    /// Never blocks: the channel has no limit. Without a listener the event is lost.
    pub fn send(&self, event: AppEvent) {
        let _ = self.0.try_send(event);
    }
}
