//! A client for the trust test (`tests/trust.sh`): sends one request to a helper service and
//! prints what came back, never a file name.
//!
//!   probe <service> read <dir>             prints `entries <count>`
//!   probe <service> delete <path>          prints `deleted` or `failed <errno> <message>`
//!   probe <service> delete-forged <path>   the same with a changed authorization
//!   probe <service> delete-freed <path>    the same with an authorization already freed
//!
//! A delete gets the delete right first, which under `test-trust` is a right anyone gets
//! without a prompt. Errors print `error <kind>`. The service is looked up in the caller's own launchd domain,
//! and the answer must come from code signed as the helper.

use std::ffi::CString;
use std::path::PathBuf;
use std::process::ExitCode;

use compactor_helper::auth::Authorization;
use compactor_helper::client::{Client, ClientError};
use compactor_helper::protocol::{Reply, Request};
use compactor_helper::trust::HELPER;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [service, verb, path] = args.as_slice() else {
        eprintln!("usage: probe <service> read|delete|delete-forged|delete-freed <path>");
        return ExitCode::from(2);
    };
    let path = PathBuf::from(path);
    // Held until the reply is in: dropping it ends the authorization.
    let mut held = None;
    let request = match verb.as_str() {
        "read" => Request::ReadDir { path },
        // Without the test right, asking would show the real password prompt.
        "delete" | "delete-forged" | "delete-freed" if !cfg!(feature = "test-trust") => {
            eprintln!("probe: deletes need the test-trust feature");
            return ExitCode::from(2);
        }
        "delete" | "delete-forged" | "delete-freed" => {
            let authorization = Authorization::ask().expect("the test right needs no prompt");
            let mut form = *authorization.external_form();
            match verb.as_str() {
                "delete-forged" => form[0] ^= 1,
                "delete-freed" => drop(authorization),
                _ => held = Some(authorization),
            }
            Request::Delete {
                authorization: form,
                paths: vec![path],
            }
        }
        _ => return ExitCode::from(2),
    };
    let service = CString::new(service.as_str()).expect("a service name without NUL");
    let client = Client::new(&service, false, &HELPER);
    match client.send(&request) {
        Ok(Reply::Entries(entries)) => println!("entries {}", entries.len()),
        Ok(Reply::Deleted(results)) => {
            for result in results {
                match result {
                    Ok(()) => println!("deleted"),
                    Err(failure) => println!("failed {} {}", failure.errno, failure.message),
                }
            }
        }
        Ok(Reply::Failed(failure)) => println!("failed {} {}", failure.errno, failure.message),
        Ok(other) => println!("unexpected {other:?}"),
        Err(error) => {
            let kind = match error {
                ClientError::Unavailable => "unavailable",
                ClientError::Untrusted => "untrusted",
                ClientError::Version => "version",
                ClientError::Malformed => "malformed",
                ClientError::NotAdmin => "not-admin",
                ClientError::Unauthorized => "unauthorized",
                ClientError::Other(_) => "other",
            };
            println!("error {kind}");
            return ExitCode::from(1);
        }
    }
    drop(held);
    ExitCode::SUCCESS
}
