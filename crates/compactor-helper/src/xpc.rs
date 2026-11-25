//! The few libxpc and libdispatch calls the helper and its client make, with owning wrappers.
//! Both libraries are part of libSystem, so nothing extra is linked.

use std::ffi::{CStr, c_char, c_int, c_void};
use std::ptr::NonNull;
use std::sync::mpsc;
use std::time::Duration;

use block2::{Block, RcBlock};

type Raw = *mut c_void;

/// Passed to `xpc_connection_create_mach_service` by the helper to listen on its service.
pub const MACH_SERVICE_LISTENER: u64 = 1 << 0;
/// Passed by a client to look the service up in the system domain, where launchd runs daemons.
pub const MACH_SERVICE_PRIVILEGED: u64 = 1 << 1;

#[allow(non_upper_case_globals)]
unsafe extern "C" {
    static _xpc_type_dictionary: u8;
    static _xpc_type_error: u8;
    static _xpc_type_connection: u8;
    static _xpc_error_connection_invalid: u8;
    static _xpc_error_connection_interrupted: u8;
    static _xpc_error_peer_code_signing_requirement: u8;
    static _xpc_error_key_description: *const c_char;

    fn xpc_retain(object: Raw) -> Raw;
    fn xpc_release(object: Raw);
    fn xpc_get_type(object: Raw) -> *const c_void;

    fn xpc_dictionary_create_empty() -> Raw;
    fn xpc_dictionary_create_reply(original: Raw) -> Raw;
    fn xpc_dictionary_get_remote_connection(dictionary: Raw) -> Raw;
    fn xpc_dictionary_set_uint64(dictionary: Raw, key: *const c_char, value: u64);
    fn xpc_dictionary_get_uint64(dictionary: Raw, key: *const c_char) -> u64;
    fn xpc_dictionary_set_data(
        dictionary: Raw,
        key: *const c_char,
        bytes: *const c_void,
        len: usize,
    );
    fn xpc_dictionary_get_data(
        dictionary: Raw,
        key: *const c_char,
        len: *mut usize,
    ) -> *const c_void;
    fn xpc_dictionary_get_string(dictionary: Raw, key: *const c_char) -> *const c_char;
    // Exported by libxpc and used by `SecCodeCreateWithXPCMessage`, not in the public headers.
    fn xpc_dictionary_get_audit_token(dictionary: Raw, token: *mut AuditToken);

    fn xpc_connection_create_mach_service(name: *const c_char, queue: Raw, flags: u64) -> Raw;
    fn xpc_connection_set_event_handler(connection: Raw, handler: &Block<dyn Fn(Raw)>);
    fn xpc_connection_set_peer_code_signing_requirement(
        connection: Raw,
        requirement: *const c_char,
    ) -> c_int;
    fn xpc_connection_resume(connection: Raw);
    fn xpc_connection_cancel(connection: Raw);
    fn xpc_connection_send_message(connection: Raw, message: Raw);
    fn xpc_connection_send_message_with_reply(
        connection: Raw,
        message: Raw,
        queue: Raw,
        handler: &Block<dyn Fn(Raw)>,
    );

    fn dispatch_main() -> !;
}

/// `audit_token_t`: who sent a message, fixed when it was sent.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct AuditToken {
    val: [u32; 8],
}

#[link(name = "bsm")]
unsafe extern "C" {
    fn audit_token_to_euid(token: AuditToken) -> libc::uid_t;
}

/// An XPC object this side holds a reference to.
pub struct Object(NonNull<c_void>);

// SAFETY: XPC objects are reference counted and safe to use from any thread.
unsafe impl Send for Object {}
// SAFETY: as above; the calls made through `&Object` are thread safe.
unsafe impl Sync for Object {}

impl Object {
    /// Takes over a reference returned by a `create` or `copy` call.
    fn owned(raw: Raw) -> Option<Object> {
        NonNull::new(raw).map(Object)
    }

    /// Takes a reference of its own to an object borrowed for the length of a handler call.
    ///
    /// # Safety
    /// `raw` is a valid XPC object for the length of this call.
    pub unsafe fn retained(raw: Raw) -> Option<Object> {
        // SAFETY: the caller passes a live object.
        NonNull::new(raw)
            .map(|raw| Object(unsafe { NonNull::new_unchecked(xpc_retain(raw.as_ptr())) }))
    }

    pub fn as_raw(&self) -> Raw {
        self.0.as_ptr()
    }

    pub fn dictionary() -> Object {
        // SAFETY: no arguments; returns a new dictionary.
        Object::owned(unsafe { xpc_dictionary_create_empty() }).expect("XPC allocates a dictionary")
    }

    /// The reply to a message that expects one.
    pub fn reply_to(message: &Object) -> Option<Object> {
        // SAFETY: a live dictionary.
        Object::owned(unsafe { xpc_dictionary_create_reply(message.as_raw()) })
    }

    pub fn is_dictionary(&self) -> bool {
        // SAFETY: a live object; the type symbols are static.
        unsafe { xpc_get_type(self.as_raw()) == (&raw const _xpc_type_dictionary).cast() }
    }

    pub fn is_connection(&self) -> bool {
        // SAFETY: as above.
        unsafe { xpc_get_type(self.as_raw()) == (&raw const _xpc_type_connection).cast() }
    }

    pub fn is_error(&self) -> bool {
        // SAFETY: as above.
        unsafe { xpc_get_type(self.as_raw()) == (&raw const _xpc_type_error).cast() }
    }

    /// Which error this is, for an object of the error type.
    pub fn error(&self) -> Option<XpcError> {
        if !self.is_error() {
            return None;
        }
        let raw = self.as_raw().cast_const().cast::<u8>();
        let known = [
            (&raw const _xpc_error_connection_invalid, XpcError::Invalid),
            (
                &raw const _xpc_error_connection_interrupted,
                XpcError::Interrupted,
            ),
            (
                &raw const _xpc_error_peer_code_signing_requirement,
                XpcError::PeerRequirement,
            ),
        ];
        Some(
            known
                .into_iter()
                .find(|(error, _)| *error == raw)
                .map_or(XpcError::Other, |(_, error)| error),
        )
    }

    /// The description an error object carries.
    pub fn description(&self) -> String {
        // SAFETY: the key is a static C string; the result lives as long as the object.
        unsafe {
            let text = xpc_dictionary_get_string(self.as_raw(), _xpc_error_key_description);
            if text.is_null() {
                String::new()
            } else {
                CStr::from_ptr(text).to_string_lossy().into_owned()
            }
        }
    }

    pub fn set_u64(&self, key: &CStr, value: u64) {
        // SAFETY: a live dictionary and a NUL-terminated key.
        unsafe { xpc_dictionary_set_uint64(self.as_raw(), key.as_ptr(), value) }
    }

    /// The value, or 0 when the key is missing or holds another type.
    pub fn u64(&self, key: &CStr) -> u64 {
        // SAFETY: as above.
        unsafe { xpc_dictionary_get_uint64(self.as_raw(), key.as_ptr()) }
    }

    pub fn set_data(&self, key: &CStr, bytes: &[u8]) {
        // SAFETY: as above; XPC copies the bytes.
        unsafe {
            xpc_dictionary_set_data(
                self.as_raw(),
                key.as_ptr(),
                bytes.as_ptr().cast(),
                bytes.len(),
            )
        }
    }

    /// The bytes of a data value, `None` when the key is missing or holds another type.
    pub fn data(&self, key: &CStr) -> Option<&[u8]> {
        let mut len = 0;
        // SAFETY: as above. The bytes live as long as the dictionary, which `&self` borrows.
        unsafe {
            let bytes = xpc_dictionary_get_data(self.as_raw(), key.as_ptr(), &mut len);
            (!bytes.is_null()).then(|| std::slice::from_raw_parts(bytes.cast::<u8>(), len))
        }
    }

    /// The effective user id of the process that sent this message, from its audit token.
    pub fn sender_euid(&self) -> libc::uid_t {
        let mut token = AuditToken::default();
        // SAFETY: a live message dictionary and room for one audit token.
        unsafe {
            xpc_dictionary_get_audit_token(self.as_raw(), &mut token);
            audit_token_to_euid(token)
        }
    }

    /// Cancels the connection this message came in on.
    pub fn cancel_connection(&self) {
        // SAFETY: a message dictionary keeps its connection; the connection is borrowed.
        unsafe {
            let connection = xpc_dictionary_get_remote_connection(self.as_raw());
            if !connection.is_null() {
                xpc_connection_cancel(connection);
            }
        }
    }

    /// Sends this reply back over the connection its request came in on.
    pub fn send_reply(&self) {
        // SAFETY: a reply dictionary keeps its connection; the connection is borrowed.
        unsafe {
            let connection = xpc_dictionary_get_remote_connection(self.as_raw());
            if !connection.is_null() {
                xpc_connection_send_message(connection, self.as_raw());
            }
        }
    }
}

impl Clone for Object {
    fn clone(&self) -> Self {
        // SAFETY: a live object.
        Object(unsafe { NonNull::new_unchecked(xpc_retain(self.as_raw())) })
    }
}

impl Drop for Object {
    fn drop(&mut self) {
        // SAFETY: this side holds one reference.
        unsafe { xpc_release(self.as_raw()) }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum XpcError {
    /// Nothing answers on the service, or the connection was cancelled.
    Invalid,
    /// The other side went away; the next message may reach a new instance.
    Interrupted,
    /// The other side's code signature doesn't satisfy the requirement.
    PeerRequirement,
    /// No reply in time.
    Timeout,
    Other,
}

/// A connection, which launchd's service lookup or the listener hands out.
#[derive(Clone)]
pub struct Connection(Object);

impl Connection {
    /// A connection to, or with [`MACH_SERVICE_LISTENER`] a listener on, a Mach service. Not
    /// resumed yet.
    pub fn mach_service(name: &CStr, flags: u64) -> Connection {
        // SAFETY: a NUL-terminated name; a NULL queue is the default target queue.
        let raw = unsafe {
            xpc_connection_create_mach_service(name.as_ptr(), std::ptr::null_mut(), flags)
        };
        Connection(Object::owned(raw).expect("XPC allocates a connection"))
    }

    /// Wraps a peer connection the listener's handler received.
    pub fn from_object(object: Object) -> Option<Connection> {
        object.is_connection().then_some(Connection(object))
    }

    /// Requires every message on this connection to come from code satisfying `requirement`.
    /// Call before [`Connection::resume`].
    pub fn require(&self, requirement: &CStr) -> bool {
        // SAFETY: a live, not yet resumed connection and a NUL-terminated requirement.
        unsafe {
            xpc_connection_set_peer_code_signing_requirement(self.0.as_raw(), requirement.as_ptr())
                == 0
        }
    }

    /// Sets the handler for incoming messages, new peers on a listener and errors. Call before
    /// [`Connection::resume`].
    pub fn on_event(&self, handler: impl Fn(Object) + Send + Sync + 'static) {
        let block = RcBlock::new(move |raw: Raw| {
            // SAFETY: XPC passes a live object for the length of the call.
            if let Some(event) = unsafe { Object::retained(raw) } {
                handler(event);
            }
        });
        // SAFETY: XPC copies the block and keeps it until the connection is cancelled.
        unsafe { xpc_connection_set_event_handler(self.0.as_raw(), &block) }
    }

    pub fn resume(&self) {
        // SAFETY: a live connection.
        unsafe { xpc_connection_resume(self.0.as_raw()) }
    }

    pub fn cancel(&self) {
        // SAFETY: a live connection.
        unsafe { xpc_connection_cancel(self.0.as_raw()) }
    }

    /// Sends a message and waits up to `timeout` for its reply, or the error object XPC
    /// delivers instead. `None` when neither came in time: XPC waits for good when launchd
    /// keeps failing to start the service, as with a helper that breaks its spawn constraint.
    pub fn send_with_reply(&self, message: &Object, timeout: Duration) -> Option<Object> {
        let (sender, reply) = mpsc::sync_channel(1);
        let handler = RcBlock::new(move |raw: Raw| {
            // SAFETY: XPC passes a live object for the length of the call.
            if let Some(object) = unsafe { Object::retained(raw) } {
                let _ = sender.try_send(object);
            }
        });
        // SAFETY: a live, resumed connection and a dictionary. XPC copies the block and calls
        // it once on a global queue.
        unsafe {
            xpc_connection_send_message_with_reply(
                self.0.as_raw(),
                message.as_raw(),
                std::ptr::null_mut(),
                &handler,
            )
        }
        reply.recv_timeout(timeout).ok()
    }
}

/// Runs the main dispatch queue for good, so the handlers get called.
pub fn run() -> ! {
    // SAFETY: called once from the main thread.
    unsafe { dispatch_main() }
}
