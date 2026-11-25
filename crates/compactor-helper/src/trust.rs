//! Who may talk to whom: the code signing requirements of the app and the helper, and the check
//! of a message's sender by its audit token.
//!
//! Each side sets the other's requirement on the connection with
//! `xpc_connection_set_peer_code_signing_requirement`, so XPC drops anything from other code
//! before a handler sees it. Each message is then checked again with
//! [`check_sender`], which asks the Security framework about the process behind the message's
//! audit token, not about a pid that could be reused.

use std::ffi::{CStr, OsStr, c_void};
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;

use crate::xpc::Object;

/// The coderscantina Developer ID team, the only signer either side accepts.
macro_rules! team {
    () => {
        "3XA3ND2F7P"
    };
}

pub const TEAM_ID: &str = team!();

/// The app: its identifier, signed by the team with a certificate Apple issued.
pub const APP_REQUIREMENT: &CStr = requirement(concat!(
    "identifier \"com.coderscantina.compactor\" and anchor apple generic and ",
    "certificate leaf[subject.OU] = \"",
    team!(),
    "\"\0"
));

/// The helper, the same way.
pub const HELPER_REQUIREMENT: &CStr = requirement(concat!(
    "identifier \"com.coderscantina.compactor.helper\" and anchor apple generic and ",
    "certificate leaf[subject.OU] = \"",
    team!(),
    "\"\0"
));

const fn requirement(text: &str) -> &CStr {
    match CStr::from_bytes_with_nul(text.as_bytes()) {
        Ok(text) => text,
        Err(_) => panic!("a requirement ends with one NUL"),
    }
}

type CFTypeRef = *const c_void;
type OSStatus = i32;

const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
const K_SEC_CS_DEFAULT_FLAGS: u32 = 0;
/// `PATH_MAX`, the buffer `CFURLGetFileSystemRepresentation` fills.
const PATH_BUFFER: usize = 1024;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFStringCreateWithBytes(
        allocator: CFTypeRef,
        bytes: *const u8,
        len: isize,
        encoding: u32,
        external: u8,
    ) -> CFTypeRef;
    fn CFURLGetFileSystemRepresentation(
        url: CFTypeRef,
        resolve: u8,
        buffer: *mut u8,
        len: isize,
    ) -> u8;
    fn CFRelease(object: CFTypeRef);
}

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    fn SecCodeCreateWithXPCMessage(
        message: *mut c_void,
        flags: u32,
        code: *mut CFTypeRef,
    ) -> OSStatus;
    fn SecRequirementCreateWithString(
        text: CFTypeRef,
        flags: u32,
        requirement: *mut CFTypeRef,
    ) -> OSStatus;
    fn SecCodeCheckValidity(code: CFTypeRef, flags: u32, requirement: CFTypeRef) -> OSStatus;
    fn SecCodeCopyPath(code: CFTypeRef, flags: u32, path: *mut CFTypeRef) -> OSStatus;
}

/// Releases a Core Foundation object on drop.
struct Cf(CFTypeRef);

impl Drop for Cf {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: this side owns the reference.
            unsafe { CFRelease(self.0) }
        }
    }
}

/// Why a sender was not trusted: the Security framework's status code.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Untrusted(pub OSStatus);

/// Checks that the process that sent `message` satisfies `requirement` right now, by the
/// message's audit token. Returns where that code is on disk: the bundle for an app.
pub fn check_sender(message: &Object, requirement: &CStr) -> Result<PathBuf, Untrusted> {
    let status = |status: OSStatus| {
        if status == 0 {
            Ok(())
        } else {
            Err(Untrusted(status))
        }
    };
    let text = requirement.to_bytes();
    // SAFETY: every out pointer is written only on success and released by `Cf`; the message
    // is a live dictionary.
    unsafe {
        let mut code = Cf(std::ptr::null());
        status(SecCodeCreateWithXPCMessage(
            message.as_raw(),
            K_SEC_CS_DEFAULT_FLAGS,
            &mut code.0,
        ))?;
        let string = Cf(CFStringCreateWithBytes(
            std::ptr::null(),
            text.as_ptr(),
            text.len() as isize,
            K_CF_STRING_ENCODING_UTF8,
            0,
        ));
        if string.0.is_null() {
            return Err(Untrusted(-1));
        }
        let mut parsed = Cf(std::ptr::null());
        status(SecRequirementCreateWithString(
            string.0,
            K_SEC_CS_DEFAULT_FLAGS,
            &mut parsed.0,
        ))?;
        status(SecCodeCheckValidity(
            code.0,
            K_SEC_CS_DEFAULT_FLAGS,
            parsed.0,
        ))?;
        let mut url = Cf(std::ptr::null());
        status(SecCodeCopyPath(code.0, K_SEC_CS_DEFAULT_FLAGS, &mut url.0))?;
        let mut buffer = [0u8; PATH_BUFFER];
        if CFURLGetFileSystemRepresentation(url.0, 1, buffer.as_mut_ptr(), PATH_BUFFER as isize)
            == 0
        {
            return Err(Untrusted(-1));
        }
        let path = CStr::from_bytes_until_nul(&buffer).map_err(|_| Untrusted(-1))?;
        Ok(PathBuf::from(OsStr::from_bytes(path.to_bytes())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_requirements_name_each_side_and_the_team() {
        let app = APP_REQUIREMENT.to_str().unwrap();
        assert!(app.starts_with("identifier \"com.coderscantina.compactor\" and"));
        let helper = HELPER_REQUIREMENT.to_str().unwrap();
        assert!(helper.starts_with("identifier \"com.coderscantina.compactor.helper\" and"));
        for text in [app, helper] {
            assert!(text.contains("anchor apple generic"));
            assert!(text.ends_with(&format!("certificate leaf[subject.OU] = \"{TEAM_ID}\"")));
        }
    }

    #[test]
    fn the_requirements_compile() {
        for requirement in [APP_REQUIREMENT, HELPER_REQUIREMENT] {
            let text = requirement.to_bytes();
            // SAFETY: as in `check_sender`.
            unsafe {
                let string = Cf(CFStringCreateWithBytes(
                    std::ptr::null(),
                    text.as_ptr(),
                    text.len() as isize,
                    K_CF_STRING_ENCODING_UTF8,
                    0,
                ));
                let mut parsed = Cf(std::ptr::null());
                assert_eq!(
                    SecRequirementCreateWithString(string.0, 0, &mut parsed.0),
                    0
                );
            }
        }
    }
}
