//! A client for the trust test (`tests/trust.sh`): sends one request to a helper service and
//! prints what came back, never a file name.
//!
//!   probe <service> read <dir>      prints `entries <count>`
//!   probe <service> delete <path>   prints `deleted` or `failed <errno> <message>`
//!
//! Errors print `error <kind>`. The service is looked up in the caller's own launchd domain,
//! and the answer must come from code signed as the helper.

use std::ffi::CString;
use std::path::PathBuf;
use std::process::ExitCode;

use compactor_helper::client::{Client, ClientError};
use compactor_helper::protocol::{Reply, Request};
use compactor_helper::trust::HELPER_REQUIREMENT;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [service, verb, path] = args.as_slice() else {
        eprintln!("usage: probe <service> read|delete <path>");
        return ExitCode::from(2);
    };
    let path = PathBuf::from(path);
    let request = match verb.as_str() {
        "read" => Request::ReadDir { path },
        "delete" => Request::Delete { paths: vec![path] },
        _ => return ExitCode::from(2),
    };
    let service = CString::new(service.as_str()).expect("a service name without NUL");
    let client = Client::new(&service, false, HELPER_REQUIREMENT);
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
                ClientError::Other(_) => "other",
            };
            println!("error {kind}");
            return ExitCode::from(1);
        }
    }
    ExitCode::SUCCESS
}
