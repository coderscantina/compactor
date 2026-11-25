//! The root helper: a launchd daemon that answers the two requests of
//! `docs/contracts/helper-protocol.md`, read directory and delete, for the signed app only.
//!
//! launchd starts it when the app sends to its Mach service. Every new connection gets the
//! app's code signing requirement before it is resumed, and every message is checked again by
//! its audit token before anything in it is read, the code and the user behind it: the helper
//! answers administrators only. A delete also carries the app's authorization for the Apply,
//! which must hold the delete right of `compactor_helper::auth`, or nothing is deleted. The
//! helper exits after [`IDLE`] without a request.
//!
//! `--service <name>` listens on another Mach service. launchd only lets a process listen on
//! the services its own plist names, so this serves the trust test, which runs the helper as
//! the ordinary user under a private name.

mod admin;
mod delete;
mod paths;

use std::ffi::CString;
use std::os::fd::AsFd;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use compactor_helper::auth::{self, ExternalForm};
use compactor_helper::protocol::{Failure, KEY_BODY, KEY_VERSION, Reply, Request, VERSION};
use compactor_helper::trust;
use compactor_helper::walk;
use compactor_helper::xpc::{self, Connection, MACH_SERVICE_LISTENER, Object, XpcError};

/// How long the helper waits for the next request before it exits.
const IDLE: Duration = Duration::from_secs(10);

static IN_FLIGHT: AtomicUsize = AtomicUsize::new(0);
static LAST_REQUEST: Mutex<Option<Instant>> = Mutex::new(None);

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let service = match (args.next().as_deref(), args.next(), args.next()) {
        (None, ..) => compactor_helper::SERVICE.to_owned(),
        (Some("--service"), Some(name), None) => match CString::new(name) {
            Ok(name) => name,
            Err(_) => return usage(),
        },
        _ => return usage(),
    };
    // A delete walk holds one descriptor per level of the tree.
    walk::raise_fd_limit();
    touch();
    std::thread::spawn(exit_when_idle);
    let listener = Connection::mach_service(&service, MACH_SERVICE_LISTENER);
    listener.on_event(|event| match Connection::from_object(event) {
        Some(peer) => accept(peer),
        // The listener itself failed: launchd took the service away.
        None => std::process::exit(1),
    });
    listener.resume();
    xpc::run()
}

fn usage() -> ExitCode {
    eprintln!("usage: compactor-helper [--service <mach service name>]");
    ExitCode::from(2)
}

/// Takes a new connection, if XPC will hold it to the app's signature.
fn accept(peer: Connection) {
    if !peer.require(trust::APP.requirement) {
        peer.cancel();
        return;
    }
    peer.on_event(|event| match event.error() {
        // XPC dropped a message from code that isn't the app. The connection ends with it.
        Some(XpcError::PeerRequirement) => eprintln!("compactor-helper: refused a caller"),
        // Any other error ends the connection, and XPC lets go of it.
        Some(_) => {}
        None if event.is_dictionary() => handle(&event),
        None => {}
    });
    peer.resume();
}

fn handle(message: &Object) {
    IN_FLIGHT.fetch_add(1, Ordering::SeqCst);
    // Before reading anything: the process behind this message, by its audit token.
    match trust::check_sender(message, &trust::APP) {
        Ok(caller) => {
            if let Some(reply) = Object::reply_to(message) {
                let answer = answer(message, &caller);
                reply.set_u64(KEY_VERSION, VERSION);
                reply.set_data(KEY_BODY, &answer.encode());
                reply.send_reply();
            }
        }
        Err(why) => {
            eprintln!("compactor-helper: refused a caller: {why:?}");
            message.cancel_connection();
        }
    }
    touch();
    IN_FLIGHT.fetch_sub(1, Ordering::SeqCst);
}

/// The reply to one request from the app bundle at `caller`.
fn answer(message: &Object, caller: &Path) -> Reply {
    if message.u64(KEY_VERSION) != VERSION {
        return Reply::UnknownVersion;
    }
    // The signature says which code sent the message, not which person runs it.
    if !admin::is_admin(message.sender_euid()) {
        return Reply::NotAdmin;
    }
    match message.data(KEY_BODY).and_then(Request::decode) {
        None => Reply::Malformed,
        Some(Request::ReadDir { path }) => match read_dir(&path) {
            Ok(entries) => Reply::Entries(entries),
            Err(failure) => Reply::Failed(failure),
        },
        Some(Request::Delete {
            authorization,
            paths,
        }) => delete_all(&authorization, &paths, caller),
    }
}

/// Deletes `paths` if `authorization` holds the delete right, and nothing otherwise.
fn delete_all(authorization: &ExternalForm, paths: &[PathBuf], caller: &Path) -> Reply {
    if !right_ready() || !auth::authorized(authorization) {
        return Reply::Unauthorized;
    }
    let protected = paths::Protected::current(Some(caller));
    Reply::Deleted(
        paths
            .iter()
            .map(|path| delete::delete(path, &protected))
            .collect(),
    )
}

/// Whether the delete right is in the authorization database as the helper wrote it. As root
/// the helper writes it on the first delete of each run, over anything another process may
/// have added: adding a right needs no password. Run as the user, as in the trust test, it
/// only looks.
fn right_ready() -> bool {
    static READY: OnceLock<bool> = OnceLock::new();
    *READY.get_or_init(|| {
        // SAFETY: geteuid has no preconditions.
        if unsafe { libc::geteuid() } != 0 {
            return auth::right_exists();
        }
        match auth::register_right() {
            Ok(()) => true,
            Err(status) => {
                eprintln!("compactor-helper: could not write the delete right: {status}");
                false
            }
        }
    })
}

/// Lists one directory, reached from `/` without following a link. Metadata only. A name that
/// isn't a plain file name is left out.
fn read_dir(path: &Path) -> Result<Vec<compactor_scan::RawEntry>, Failure> {
    let parts = walk::components(path)?;
    let dirs = walk::open_dirs(&parts)?;
    compactor_scan::read_dir_at(dirs.dir.as_fd())
        .map(|(entries, _)| entries)
        .map_err(|error| Failure::os(&error))
}

fn touch() {
    *LAST_REQUEST
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Instant::now());
}

/// Exits once no request has run for [`IDLE`]. launchd starts the helper again on the next
/// message, and the app's connection reconnects.
fn exit_when_idle() {
    loop {
        std::thread::sleep(Duration::from_secs(1));
        let last = *LAST_REQUEST
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let idle = last.is_none_or(|last| last.elapsed() >= IDLE);
        if idle && IN_FLIGHT.load(Ordering::SeqCst) == 0 {
            std::process::exit(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_dir_lists_one_directory_and_refuses_links_and_relative_paths() {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        std::fs::create_dir(root.join("sub")).unwrap();
        std::fs::write(root.join("sub/inner"), b"x").unwrap();
        std::fs::write(root.join("file"), vec![1u8; 5000]).unwrap();
        std::os::unix::fs::symlink(root.join("sub"), root.join("link")).unwrap();
        let mut names: Vec<_> = read_dir(&root)
            .unwrap()
            .into_iter()
            .map(|entry| (entry.name.into_string().unwrap(), entry.kind, entry.logical))
            .collect();
        names.sort_by(|a, b| a.0.cmp(&b.0));
        use compactor_scan::Kind;
        assert_eq!(
            names,
            [
                ("file".into(), Kind::File, 5000),
                (
                    "link".into(),
                    Kind::Symlink,
                    root.join("sub").as_os_str().len() as u64
                ),
                ("sub".into(), Kind::Directory, 0),
            ]
        );
        assert_eq!(read_dir(&root.join("link")).unwrap_err().errno, libc::ELOOP);
        assert_eq!(read_dir(Path::new("tmp")).unwrap_err().errno, libc::EINVAL);
        assert_eq!(
            read_dir(&root.join("sub/..")).unwrap_err().errno,
            libc::EINVAL
        );
    }

    #[test]
    fn a_delete_without_a_valid_authorization_removes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        let victim = root.join("victim");
        std::fs::write(&victim, b"x").unwrap();
        for authorization in [
            [0; auth::EXTERNAL_FORM_LEN],
            [0xa5; auth::EXTERNAL_FORM_LEN],
        ] {
            assert_eq!(
                delete_all(
                    &authorization,
                    std::slice::from_ref(&victim),
                    Path::new("/x")
                ),
                Reply::Unauthorized
            );
        }
        assert!(victim.exists());
    }
}
