//! The app's side of a connection: send a request, check who answered, decode the reply.

use std::ffi::{CStr, CString};
use std::fmt;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use crate::protocol::{KEY_BODY, KEY_VERSION, Reply, Request, VERSION};
use crate::trust::{self, Peer};
use crate::xpc::{Connection, MACH_SERVICE_PRIVILEGED, Object, XpcError};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClientError {
    /// Nothing answers: the helper isn't registered or launchd won't start it.
    Unavailable,
    /// What answered isn't the helper signed by the team.
    Untrusted,
    /// The helper is from another bundle version and needs registering again.
    Version,
    /// The reply didn't decode, or the helper didn't understand the request.
    Malformed,
    /// The user isn't an administrator, and the helper answers administrators only.
    NotAdmin,
    /// The helper didn't accept the delete's authorization and deleted nothing.
    Unauthorized,
    Other(String),
}

impl fmt::Display for ClientError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ClientError::Unavailable => f.write_str("The helper isn't running"),
            ClientError::Untrusted => f.write_str("The helper's signature doesn't match"),
            ClientError::Version => f.write_str("The helper is out of date, register it again"),
            ClientError::Malformed => f.write_str("The helper sent an unreadable reply"),
            ClientError::NotAdmin => f.write_str("The helper only works for administrators"),
            ClientError::Unauthorized => {
                f.write_str("The helper didn't accept the administrator's password")
            }
            ClientError::Other(text) => f.write_str(text),
        }
    }
}

impl std::error::Error for ClientError {}

/// How long a directory read may take before the helper counts as not answering.
const READ_TIMEOUT: Duration = Duration::from_secs(30);
/// How long one delete may take: a large folder owned by root takes minutes.
const DELETE_TIMEOUT: Duration = Duration::from_secs(15 * 60);

/// A connection to one helper service, opened on first use and opened again after an error.
pub struct Client {
    service: CString,
    flags: u64,
    peer: &'static Peer,
    connection: Mutex<Option<Connection>>,
}

impl Client {
    /// The installed helper: the system service, signed as the helper.
    pub fn system() -> Client {
        Client::new(crate::SERVICE, true, &trust::HELPER)
    }

    /// A client of `service`, looked up in the system domain when `privileged`, whose answers
    /// must come from `peer`.
    pub fn new(service: &CStr, privileged: bool, peer: &'static Peer) -> Client {
        Client {
            service: service.to_owned(),
            flags: if privileged {
                MACH_SERVICE_PRIVILEGED
            } else {
                0
            },
            peer,
            connection: Mutex::new(None),
        }
    }

    /// Sends one request and waits for its reply. Safe to call from several threads.
    pub fn send(&self, request: &Request) -> Result<Reply, ClientError> {
        let message = Object::dictionary();
        message.set_u64(KEY_VERSION, VERSION);
        message.set_data(KEY_BODY, &request.encode());
        // A helper that exited while idle interrupts the connection once; launchd starts a new
        // one for the next message.
        let timeout = match request {
            Request::ReadDir { .. } => READ_TIMEOUT,
            Request::Delete { .. } => DELETE_TIMEOUT,
        };
        match self.send_once(&message, timeout) {
            Err(XpcError::Interrupted) => self.send_once(&message, timeout),
            other => other,
        }
        .map_err(|error| {
            self.forget();
            match error {
                XpcError::PeerRequirement => ClientError::Untrusted,
                XpcError::Invalid | XpcError::Interrupted | XpcError::Timeout => {
                    ClientError::Unavailable
                }
                XpcError::Other => ClientError::Other("The helper connection failed".into()),
            }
        })
        .and_then(|reply| self.decode(&reply))
    }

    fn send_once(&self, message: &Object, timeout: Duration) -> Result<Object, XpcError> {
        let connection = self.connection()?;
        let reply = connection
            .send_with_reply(message, timeout)
            .ok_or(XpcError::Timeout)?;
        match reply.error() {
            Some(error) => Err(error),
            None => Ok(reply),
        }
    }

    fn decode(&self, reply: &Object) -> Result<Reply, ClientError> {
        if !reply.is_dictionary() {
            return Err(ClientError::Malformed);
        }
        // The connection checked the helper already; this checks the process behind this reply.
        trust::check_sender(reply, self.peer).map_err(|_| ClientError::Untrusted)?;
        if reply.u64(KEY_VERSION) != VERSION {
            return Err(ClientError::Version);
        }
        match reply.data(KEY_BODY).and_then(Reply::decode) {
            Some(Reply::UnknownVersion) => Err(ClientError::Version),
            Some(Reply::NotAdmin) => Err(ClientError::NotAdmin),
            Some(Reply::Unauthorized) => Err(ClientError::Unauthorized),
            Some(Reply::Malformed) | None => Err(ClientError::Malformed),
            Some(reply) => Ok(reply),
        }
    }

    fn connection(&self) -> Result<Connection, XpcError> {
        let mut slot = self
            .connection
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(connection) = &*slot {
            return Ok(connection.clone());
        }
        let connection = Connection::mach_service(&self.service, self.flags);
        if !connection.require(self.peer.requirement) {
            connection.cancel();
            return Err(XpcError::Other);
        }
        // Replies and errors arrive through the reply handler of each message.
        connection.on_event(|_| {});
        connection.resume();
        *slot = Some(connection.clone());
        Ok(connection)
    }

    fn forget(&self) {
        let old = self
            .connection
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(old) = old {
            old.cancel();
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.forget();
    }
}
