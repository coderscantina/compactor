//! The two requests and their replies, and their encoding into the bytes of one XPC data value.
//!
//! A message is an XPC dictionary with [`KEY_VERSION`] (uint64) and [`KEY_BODY`] (data). The body
//! is a tag byte and the fields in order: integers little endian, a byte string as a `u32`
//! length and the bytes, a list as a `u32` count and the items, the delete's authorization as
//! its 32 bytes. Decoding checks every length
//! against the bytes left, so a count can't make it allocate more than the message holds.

use std::ffi::OsString;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use compactor_scan::{Kind, RawEntry};

use crate::auth::{EXTERNAL_FORM_LEN, ExternalForm};

/// Raised whenever a request or reply changes shape. App and helper ship together, so a helper
/// that sees another version was registered from an older or newer bundle.
pub const VERSION: u64 = 3;

pub const KEY_VERSION: &std::ffi::CStr = c"version";
pub const KEY_BODY: &std::ffi::CStr = c"body";

/// The largest request body the helper decodes. A delete of a few thousand deep paths fits.
pub const MAX_REQUEST: usize = 4 << 20;
/// The most paths one delete request carries.
pub const MAX_PATHS: usize = 4096;
/// The longest path a request carries. Deeper paths than `PATH_MAX` are fine, the helper opens
/// them one component at a time.
pub const MAX_PATH: usize = 16 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    /// Lists one directory, not recursive. Metadata only.
    ReadDir { path: PathBuf },
    /// Deletes each path for good, with a result per path. `authorization` is the external
    /// form of the app's authorization for this Apply, which must hold the delete right.
    Delete {
        authorization: ExternalForm,
        paths: Vec<PathBuf>,
    },
}

/// Why a path wasn't read or removed: the OS error number and a short sentence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub errno: i32,
    pub message: String,
}

impl Failure {
    pub fn new(errno: i32, message: impl Into<String>) -> Failure {
        Failure {
            errno,
            message: message.into(),
        }
    }

    pub fn os(error: &std::io::Error) -> Failure {
        let errno = error.raw_os_error().unwrap_or(libc::EIO);
        let text = error.to_string();
        // `Operation not permitted (os error 1)` reads better without the code.
        let message = text.split(" (os error").next().unwrap_or(&text).to_string();
        Failure { errno, message }
    }
}

impl From<Failure> for std::io::Error {
    fn from(failure: Failure) -> Self {
        let kind = std::io::Error::from_raw_os_error(failure.errno).kind();
        std::io::Error::new(kind, failure.message)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    Entries(Vec<RawEntry>),
    /// One result per path of the delete request, in order.
    Deleted(Vec<Result<(), Failure>>),
    /// The directory wasn't read.
    Failed(Failure),
    /// The request carried another protocol version: the helper was registered from another
    /// bundle and needs registering again.
    UnknownVersion,
    /// The request didn't decode.
    Malformed,
    /// The user running the app is not an administrator, so the helper does nothing for them.
    NotAdmin,
    /// The delete's authorization doesn't hold the delete right: nothing was deleted.
    Unauthorized,
}

const READ_DIR: u8 = 1;
const DELETE: u8 = 2;

const ENTRIES: u8 = 1;
const DELETED: u8 = 2;
const FAILED: u8 = 3;
const UNKNOWN_VERSION: u8 = 4;
const MALFORMED: u8 = 5;
const NOT_ADMIN: u8 = 6;
const UNAUTHORIZED: u8 = 7;

impl Request {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Writer::default();
        match self {
            Request::ReadDir { path } => {
                out.u8(READ_DIR);
                out.bytes(path.as_os_str().as_bytes());
            }
            Request::Delete {
                authorization,
                paths,
            } => {
                out.u8(DELETE);
                out.0.extend_from_slice(authorization);
                out.len(paths.len());
                for path in paths {
                    out.bytes(path.as_os_str().as_bytes());
                }
            }
        }
        out.0
    }

    /// `None` for anything that isn't exactly one well-formed request within the limits.
    pub fn decode(body: &[u8]) -> Option<Request> {
        if body.len() > MAX_REQUEST {
            return None;
        }
        let mut input = Reader(body);
        let request = match input.u8()? {
            READ_DIR => Request::ReadDir {
                path: input.path()?,
            },
            DELETE => {
                let authorization = input.take(EXTERNAL_FORM_LEN)?.try_into().ok()?;
                let count = input.count(4)?;
                if count == 0 || count > MAX_PATHS {
                    return None;
                }
                let paths = (0..count)
                    .map(|_| input.path())
                    .collect::<Option<Vec<_>>>()?;
                Request::Delete {
                    authorization,
                    paths,
                }
            }
            _ => return None,
        };
        input.0.is_empty().then_some(request)
    }
}

impl Reply {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Writer::default();
        match self {
            Reply::Entries(entries) => {
                out.u8(ENTRIES);
                out.len(entries.len());
                for entry in entries {
                    out.u8(match entry.kind {
                        Kind::File => 0,
                        Kind::Directory => 1,
                        Kind::Symlink => 2,
                        Kind::Other => 3,
                    });
                    out.u64(entry.disk);
                    out.u64(entry.logical);
                    out.u64(entry.nlink);
                    out.u64(entry.ino);
                    out.u64(entry.dev);
                    out.bytes(entry.name.as_bytes());
                }
            }
            Reply::Deleted(results) => {
                out.u8(DELETED);
                out.len(results.len());
                for result in results {
                    match result {
                        Ok(()) => out.u8(0),
                        Err(failure) => {
                            out.u8(1);
                            out.failure(failure);
                        }
                    }
                }
            }
            Reply::Failed(failure) => {
                out.u8(FAILED);
                out.failure(failure);
            }
            Reply::UnknownVersion => out.u8(UNKNOWN_VERSION),
            Reply::Malformed => out.u8(MALFORMED),
            Reply::NotAdmin => out.u8(NOT_ADMIN),
            Reply::Unauthorized => out.u8(UNAUTHORIZED),
        }
        out.0
    }

    pub fn decode(body: &[u8]) -> Option<Reply> {
        let mut input = Reader(body);
        let reply = match input.u8()? {
            ENTRIES => {
                // The fixed part of an entry is 45 bytes, the name at least its length.
                let count = input.count(45)?;
                let entries = (0..count)
                    .map(|_| {
                        let kind = match input.u8()? {
                            0 => Kind::File,
                            1 => Kind::Directory,
                            2 => Kind::Symlink,
                            3 => Kind::Other,
                            _ => return None,
                        };
                        Some(RawEntry {
                            kind,
                            disk: input.u64()?,
                            logical: input.u64()?,
                            nlink: input.u64()?,
                            ino: input.u64()?,
                            dev: input.u64()?,
                            name: OsString::from_vec(input.bytes()?.to_vec()),
                        })
                    })
                    .collect::<Option<Vec<_>>>()?;
                Reply::Entries(entries)
            }
            DELETED => {
                let count = input.count(1)?;
                let results = (0..count)
                    .map(|_| match input.u8()? {
                        0 => Some(Ok(())),
                        1 => Some(Err(input.failure()?)),
                        _ => None,
                    })
                    .collect::<Option<Vec<_>>>()?;
                Reply::Deleted(results)
            }
            FAILED => Reply::Failed(input.failure()?),
            UNKNOWN_VERSION => Reply::UnknownVersion,
            MALFORMED => Reply::Malformed,
            NOT_ADMIN => Reply::NotAdmin,
            UNAUTHORIZED => Reply::Unauthorized,
            _ => return None,
        };
        input.0.is_empty().then_some(reply)
    }
}

#[derive(Default)]
struct Writer(Vec<u8>);

impl Writer {
    fn u8(&mut self, value: u8) {
        self.0.push(value);
    }

    fn u64(&mut self, value: u64) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    fn len(&mut self, len: usize) {
        let len = u32::try_from(len).expect("a message holds fewer than 4 billion items");
        self.0.extend_from_slice(&len.to_le_bytes());
    }

    fn bytes(&mut self, bytes: &[u8]) {
        self.len(bytes.len());
        self.0.extend_from_slice(bytes);
    }

    fn failure(&mut self, failure: &Failure) {
        self.0.extend_from_slice(&failure.errno.to_le_bytes());
        self.bytes(failure.message.as_bytes());
    }
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, len: usize) -> Option<&'a [u8]> {
        let (head, rest) = self.0.split_at_checked(len)?;
        self.0 = rest;
        Some(head)
    }

    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }

    /// A count of items that are at least `min` bytes each, so it can't exceed the bytes left.
    fn count(&mut self, min: usize) -> Option<usize> {
        let count = self.u32()? as usize;
        (count.checked_mul(min)? <= self.0.len()).then_some(count)
    }

    fn bytes(&mut self) -> Option<&'a [u8]> {
        let len = self.u32()? as usize;
        self.take(len)
    }

    fn path(&mut self) -> Option<PathBuf> {
        let bytes = self.bytes()?;
        (!bytes.is_empty() && bytes.len() <= MAX_PATH && !bytes.contains(&0))
            .then(|| Path::new(std::ffi::OsStr::from_bytes(bytes)).to_path_buf())
    }

    fn failure(&mut self) -> Option<Failure> {
        let errno = i32::from_le_bytes(self.take(4)?.try_into().ok()?);
        let message = String::from_utf8(self.bytes()?.to_vec()).ok()?;
        Some(Failure { errno, message })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &[u8]) -> RawEntry {
        RawEntry {
            name: OsString::from_vec(name.to_vec()),
            kind: Kind::Directory,
            disk: 4096,
            logical: 0,
            nlink: 3,
            ino: 42,
            dev: u64::MAX,
        }
    }

    #[test]
    fn requests_and_replies_survive_a_round_trip() {
        let requests = [
            Request::ReadDir {
                path: "/private/var/root".into(),
            },
            Request::Delete {
                authorization: std::array::from_fn(|index| index as u8),
                paths: vec![
                    "/a".into(),
                    PathBuf::from(OsString::from_vec(b"/\xff".to_vec())),
                ],
            },
        ];
        for request in requests {
            assert_eq!(Request::decode(&request.encode()), Some(request));
        }
        let replies = [
            Reply::Entries(vec![entry(b"a"), entry(b"\xfe\xff")]),
            Reply::Deleted(vec![Ok(()), Err(Failure::new(libc::EPERM, "Refused"))]),
            Reply::Failed(Failure::new(libc::ENOENT, "No such file or directory")),
            Reply::UnknownVersion,
            Reply::Malformed,
            Reply::NotAdmin,
            Reply::Unauthorized,
        ];
        for reply in replies {
            assert_eq!(Reply::decode(&reply.encode()), Some(reply));
        }
    }

    #[test]
    fn malformed_bodies_are_rejected_without_allocating_for_their_counts() {
        let good = Request::Delete {
            authorization: [7; EXTERNAL_FORM_LEN],
            paths: vec!["/a".into()],
        }
        .encode();
        // Every truncation, and trailing bytes.
        for len in 0..good.len() {
            assert_eq!(Request::decode(&good[..len]), None, "{len}");
        }
        assert_eq!(Request::decode(&[good.as_slice(), &[0]].concat()), None);
        // A delete without the authorization, as protocol version 2 sent it.
        let mut unauthorized = Writer::default();
        unauthorized.u8(DELETE);
        unauthorized.len(1);
        unauthorized.bytes(b"/a");
        assert_eq!(Request::decode(&unauthorized.0), None);
        // A count of four billion paths in a body of 41 bytes.
        let mut huge = vec![DELETE];
        huge.extend_from_slice(&[0; EXTERNAL_FORM_LEN]);
        huge.extend_from_slice(&[0xff, 0xff, 0xff, 0xff, 0, 0, 0, 0]);
        assert_eq!(Request::decode(&huge), None);
        assert_eq!(Reply::decode(&[ENTRIES, 0xff, 0xff, 0xff, 0xff]), None);
        // Unknown tags, empty and NUL-holding paths, too many paths.
        assert_eq!(Request::decode(&[9]), None);
        let read = |path: &[u8]| {
            let mut out = Writer::default();
            out.u8(READ_DIR);
            out.bytes(path);
            Request::decode(&out.0)
        };
        assert_eq!(read(b""), None);
        assert_eq!(read(b"/a\0b"), None);
        assert_eq!(read(&vec![b'a'; MAX_PATH + 1]), None);
        let mut many = Writer::default();
        many.u8(DELETE);
        many.0.extend_from_slice(&[0; EXTERNAL_FORM_LEN]);
        many.len(MAX_PATHS + 1);
        for _ in 0..=MAX_PATHS {
            many.bytes(b"/a");
        }
        assert_eq!(Request::decode(&many.0), None);
    }
}
