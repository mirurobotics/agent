// internal crates
use crate::errors::Trace;

pub type SendActorMessageErr = crate::cache::errors::SendActorMessageErr;
pub type ReceiveActorMessageErr = crate::cache::errors::ReceiveActorMessageErr;

#[derive(Debug, thiserror::Error)]
#[error("event store I/O error: {0}")]
pub struct IoErr(pub std::io::Error);
impl crate::errors::Error for IoErr {}

#[derive(Debug, thiserror::Error)]
#[error("event serialization error: {0}")]
pub struct SerializationErr(pub serde_json::Error);
impl crate::errors::Error for SerializationErr {}

#[derive(Debug, thiserror::Error)]
#[error("unknown event type '{0}'")]
pub struct UnknownEventTypeErr(pub String);
impl crate::errors::Error for UnknownEventTypeErr {}

#[derive(Debug, thiserror::Error)]
#[error("cursor {requested} has expired; earliest available event is {earliest_available}")]
pub struct CursorExpiredErr {
    pub earliest_available: i64,
    pub requested: i64,
    pub trace: Box<Trace>,
}

impl crate::errors::Error for CursorExpiredErr {
    fn code(&self) -> crate::errors::Code {
        crate::errors::Code::CursorExpired
    }
    fn http_status(&self) -> crate::errors::HTTPCode {
        crate::errors::HTTPCode::GONE
    }
}

#[derive(Debug, thiserror::Error)]
#[error("malformed cursor value")]
pub struct MalformedCursorErr {
    pub trace: Box<Trace>,
}

impl crate::errors::Error for MalformedCursorErr {
    fn code(&self) -> crate::errors::Code {
        crate::errors::Code::MalformedCursor
    }
    fn http_status(&self) -> crate::errors::HTTPCode {
        crate::errors::HTTPCode::BAD_REQUEST
    }
}

#[derive(Debug, thiserror::Error)]
#[error("event ID overflow: no ID can follow {event_id}")]
pub struct EventIdOverflowErr {
    pub event_id: i64,
    pub trace: Box<Trace>,
}

impl crate::errors::Error for EventIdOverflowErr {}

#[derive(Debug, thiserror::Error)]
pub enum EventsErr {
    #[error(transparent)]
    IoErr(IoErr),
    #[error(transparent)]
    FileSysErr(#[from] crate::filesys::FileSysErr),
    #[error(transparent)]
    SerializationErr(SerializationErr),
    #[error(transparent)]
    UnknownEventTypeErr(UnknownEventTypeErr),
    #[error(transparent)]
    CursorExpiredErr(CursorExpiredErr),
    #[error(transparent)]
    MalformedCursorErr(MalformedCursorErr),
    #[error(transparent)]
    EventIdOverflowErr(EventIdOverflowErr),
    #[error(transparent)]
    SendActorMessageErr(SendActorMessageErr),
    #[error(transparent)]
    ReceiveActorMessageErr(ReceiveActorMessageErr),
}

impl From<std::io::Error> for EventsErr {
    fn from(err: std::io::Error) -> Self {
        Self::IoErr(IoErr(err))
    }
}

impl From<serde_json::Error> for EventsErr {
    fn from(err: serde_json::Error) -> Self {
        Self::SerializationErr(SerializationErr(err))
    }
}

crate::impl_error!(EventsErr {
    IoErr,
    FileSysErr,
    SerializationErr,
    UnknownEventTypeErr,
    CursorExpiredErr,
    MalformedCursorErr,
    EventIdOverflowErr,
    SendActorMessageErr,
    ReceiveActorMessageErr,
});
