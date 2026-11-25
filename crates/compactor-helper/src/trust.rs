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

/// The app's signing identifier. The `test-trust` feature swaps in a test-only one, so the
/// trust test never signs anything with the production identifiers.
#[cfg(not(feature = "test-trust"))]
macro_rules! app_id {
    () => {
        "com.coderscantina.compactor"
    };
}
#[cfg(feature = "test-trust")]
macro_rules! app_id {
    () => {
        "com.coderscantina.compactor.test"
    };
}

/// The helper's signing identifier, swapped the same way.
#[cfg(not(feature = "test-trust"))]
macro_rules! helper_id {
    () => {
        "com.coderscantina.compactor.helper"
    };
}
#[cfg(feature = "test-trust")]
macro_rules! helper_id {
    () => {
        "com.coderscantina.compactor.helper.test"
    };
}

/// Code with this identifier signed with a Developer ID Application certificate of the team:
/// the requirement `codesign -d -r-` prints for the bundled app, issued by Apple's Developer ID
/// intermediate (`6.2.6`) to a Developer ID leaf (`6.1.13`).
macro_rules! developer_id {
    ($id:expr) => {
        concat!(
            "identifier \"",
            $id,
            "\" and anchor apple generic and ",
            "certificate 1[field.1.2.840.113635.100.6.2.6] exists and ",
            "certificate leaf[field.1.2.840.113635.100.6.1.13] exists and ",
            "certificate leaf[subject.OU] = \"",
            team!(),
            "\"\0"
        )
    };
}

pub const TEAM_ID: &str = team!();
pub const APP_ID: &str = app_id!();
pub const HELPER_ID: &str = helper_id!();

/// The app: its identifier, signed by the team with its Developer ID.
pub const APP_REQUIREMENT: &CStr = requirement(developer_id!(app_id!()));

/// The helper, the same way.
pub const HELPER_REQUIREMENT: &CStr = requirement(developer_id!(helper_id!()));

/// The oldest app the helper answers, by its `CFBundleVersion`. Raised to the new version
/// whenever a release fixes a security bug on the app's side, so an older signed copy can't
/// use a newer helper.
pub const MIN_CLIENT_VERSION: &str = "26.11.0";

/// The other side of a connection: what its code signature must satisfy.
pub struct Peer {
    pub requirement: &'static CStr,
    /// The lowest `CFBundleVersion` accepted, for code that has an Info.plist.
    pub min_version: Option<&'static str>,
}

/// The app, as the helper checks it.
pub const APP: Peer = Peer {
    requirement: APP_REQUIREMENT,
    min_version: Some(MIN_CLIENT_VERSION),
};

/// The helper, as the app checks it. It has no Info.plist.
pub const HELPER: Peer = Peer {
    requirement: HELPER_REQUIREMENT,
    min_version: None,
};

/// Entitlements that let other code into a process: a debugger, unsigned libraries, or
/// libraries chosen through the environment. Neither side has them, and neither accepts a peer
/// that does.
const FORBIDDEN_ENTITLEMENTS: [&str; 3] = [
    "com.apple.security.get-task-allow",
    "com.apple.security.cs.disable-library-validation",
    "com.apple.security.cs.allow-dyld-environment-variables",
];

const fn requirement(text: &str) -> &CStr {
    match CStr::from_bytes_with_nul(text.as_bytes()) {
        Ok(text) => text,
        Err(_) => panic!("a requirement ends with one NUL"),
    }
}

pub(crate) type CFTypeRef = *const c_void;
type OSStatus = i32;

const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
const K_CF_NUMBER_SINT64_TYPE: isize = 4;
const K_SEC_CS_DEFAULT_FLAGS: u32 = 0;
const K_SEC_CS_SIGNING_INFORMATION: u32 = 1 << 1;
const K_SEC_CS_REQUIREMENT_INFORMATION: u32 = 1 << 2;
/// `kSecCodeSignatureRuntime`: signed with the hardened runtime.
const K_SEC_CODE_SIGNATURE_RUNTIME: i64 = 0x10000;
/// Room for a `CFBundleVersion`.
const VERSION_BUFFER: usize = 64;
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
    fn CFGetTypeID(object: CFTypeRef) -> usize;
    fn CFDictionaryGetTypeID() -> usize;
    fn CFNumberGetTypeID() -> usize;
    fn CFStringGetTypeID() -> usize;
    fn CFDictionaryGetValue(dictionary: CFTypeRef, key: CFTypeRef) -> CFTypeRef;
    fn CFDictionaryContainsKey(dictionary: CFTypeRef, key: CFTypeRef) -> u8;
    fn CFNumberGetValue(number: CFTypeRef, kind: isize, value: *mut c_void) -> u8;
    fn CFStringGetCString(string: CFTypeRef, buffer: *mut u8, len: isize, encoding: u32) -> u8;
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
    fn SecCodeCopySigningInformation(
        code: CFTypeRef,
        flags: u32,
        information: *mut CFTypeRef,
    ) -> OSStatus;
    static kSecCodeInfoFlags: CFTypeRef;
    static kSecCodeInfoEntitlementsDict: CFTypeRef;
    static kSecCodeInfoPList: CFTypeRef;
}

/// Releases a Core Foundation object on drop.
pub(crate) struct Cf(pub(crate) CFTypeRef);

impl Drop for Cf {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: this side owns the reference.
            unsafe { CFRelease(self.0) }
        }
    }
}

/// Why a sender was not trusted.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Untrusted {
    /// The Security framework's status code: no such code, or the requirement isn't met.
    Status(OSStatus),
    /// Signed without the hardened runtime.
    NotHardened,
    /// Signed with an entitlement that lets other code in.
    Entitlement,
    /// An app older than [`MIN_CLIENT_VERSION`], or without a readable version.
    TooOld,
    /// The signing information didn't read.
    Unreadable,
}

/// A Core Foundation string, owned.
pub(crate) fn cf_string(text: &str) -> Result<Cf, Untrusted> {
    // SAFETY: valid UTF-8 bytes of the given length.
    let string = Cf(unsafe {
        CFStringCreateWithBytes(
            std::ptr::null(),
            text.as_ptr(),
            text.len() as isize,
            K_CF_STRING_ENCODING_UTF8,
            0,
        )
    });
    if string.0.is_null() {
        Err(Untrusted::Unreadable)
    } else {
        Ok(string)
    }
}

/// The value of `key` in `dictionary` if it has the type `type_id`. Borrowed from the dictionary.
///
/// # Safety
/// `dictionary` is a live CFDictionary and `key` a live CF object.
unsafe fn get(dictionary: CFTypeRef, key: CFTypeRef, type_id: usize) -> Option<CFTypeRef> {
    // SAFETY: as the caller promises.
    unsafe {
        let value = CFDictionaryGetValue(dictionary, key);
        (!value.is_null() && CFGetTypeID(value) == type_id).then_some(value)
    }
}

/// Checks that the process that sent `message` is `peer` right now, by the message's audit
/// token: its signature satisfies the requirement, it runs with the hardened runtime and none
/// of [`FORBIDDEN_ENTITLEMENTS`], and an app is no older than the peer's minimum version.
/// Returns where that code is on disk: the bundle for an app.
pub fn check_sender(message: &Object, peer: &Peer) -> Result<PathBuf, Untrusted> {
    let status = |status: OSStatus| {
        if status == 0 {
            Ok(())
        } else {
            Err(Untrusted::Status(status))
        }
    };
    let text = peer.requirement.to_bytes();
    // SAFETY: every out pointer is written only on success and released by `Cf`; the message
    // is a live dictionary; values read from a dictionary are borrowed while it lives.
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
            return Err(Untrusted::Unreadable);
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

        let mut info = Cf(std::ptr::null());
        status(SecCodeCopySigningInformation(
            code.0,
            K_SEC_CS_SIGNING_INFORMATION | K_SEC_CS_REQUIREMENT_INFORMATION,
            &mut info.0,
        ))?;
        let flags = get(info.0, kSecCodeInfoFlags, CFNumberGetTypeID())
            .and_then(|number| {
                let mut flags = 0i64;
                (CFNumberGetValue(number, K_CF_NUMBER_SINT64_TYPE, (&raw mut flags).cast()) != 0)
                    .then_some(flags)
            })
            .ok_or(Untrusted::Unreadable)?;
        if flags & K_SEC_CODE_SIGNATURE_RUNTIME == 0 {
            return Err(Untrusted::NotHardened);
        }
        // No entitlements at all leaves the key out.
        let entitlements = CFDictionaryGetValue(info.0, kSecCodeInfoEntitlementsDict);
        if !entitlements.is_null() {
            if CFGetTypeID(entitlements) != CFDictionaryGetTypeID() {
                return Err(Untrusted::Unreadable);
            }
            for name in FORBIDDEN_ENTITLEMENTS {
                if CFDictionaryContainsKey(entitlements, cf_string(name)?.0) != 0 {
                    return Err(Untrusted::Entitlement);
                }
            }
        }
        if let Some(floor) = peer.min_version {
            let version = get(info.0, kSecCodeInfoPList, CFDictionaryGetTypeID())
                .and_then(|plist| {
                    let key = cf_string("CFBundleVersion").ok()?;
                    get(plist, key.0, CFStringGetTypeID())
                })
                .and_then(|version| {
                    let mut buffer = [0u8; VERSION_BUFFER];
                    (CFStringGetCString(
                        version,
                        buffer.as_mut_ptr(),
                        VERSION_BUFFER as isize,
                        K_CF_STRING_ENCODING_UTF8,
                    ) != 0)
                        .then(|| {
                            CStr::from_bytes_until_nul(&buffer)
                                .ok()
                                .and_then(|text| text.to_str().ok())
                                .map(str::to_owned)
                        })
                        .flatten()
                });
            if !version.is_some_and(|version| at_least(&version, floor)) {
                return Err(Untrusted::TooOld);
            }
        }

        let mut url = Cf(std::ptr::null());
        status(SecCodeCopyPath(code.0, K_SEC_CS_DEFAULT_FLAGS, &mut url.0))?;
        let mut buffer = [0u8; PATH_BUFFER];
        if CFURLGetFileSystemRepresentation(url.0, 1, buffer.as_mut_ptr(), PATH_BUFFER as isize)
            == 0
        {
            return Err(Untrusted::Unreadable);
        }
        let path = CStr::from_bytes_until_nul(&buffer).map_err(|_| Untrusted::Unreadable)?;
        Ok(PathBuf::from(OsStr::from_bytes(path.to_bytes())))
    }
}

/// Whether the dotted version `version` is at least `floor`, comparing each number, a missing
/// one as 0. A version that isn't dotted numbers is not.
fn at_least(version: &str, floor: &str) -> bool {
    let numbers = |text: &str| {
        text.split('.')
            .map(str::parse::<u64>)
            .collect::<Result<Vec<_>, _>>()
            .ok()
    };
    let (Some(version), Some(floor)) = (numbers(version), numbers(floor)) else {
        return false;
    };
    let len = version.len().max(floor.len());
    let at = |numbers: &[u64], index: usize| numbers.get(index).copied().unwrap_or(0);
    (0..len)
        .map(|index| at(&version, index))
        .cmp((0..len).map(|index| at(&floor, index)))
        .is_ge()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_requirements_name_each_side_and_the_developer_id_of_the_team() {
        let app = APP_REQUIREMENT.to_str().unwrap();
        assert!(app.starts_with(&format!("identifier \"{APP_ID}\" and")));
        let helper = HELPER_REQUIREMENT.to_str().unwrap();
        assert!(helper.starts_with(&format!("identifier \"{HELPER_ID}\" and")));
        for text in [app, helper] {
            assert!(text.contains("anchor apple generic"));
            assert!(text.contains("certificate 1[field.1.2.840.113635.100.6.2.6] exists"));
            assert!(text.contains("certificate leaf[field.1.2.840.113635.100.6.1.13] exists"));
            assert!(text.ends_with(&format!("certificate leaf[subject.OU] = \"{TEAM_ID}\"")));
        }
        #[cfg(not(feature = "test-trust"))]
        assert_eq!(
            (APP_ID, HELPER_ID),
            (
                "com.coderscantina.compactor",
                "com.coderscantina.compactor.helper"
            )
        );
    }

    #[test]
    fn the_requirements_compile() {
        for requirement in [APP_REQUIREMENT, HELPER_REQUIREMENT] {
            let string = cf_string(requirement.to_str().unwrap()).unwrap();
            let mut parsed = Cf(std::ptr::null());
            // SAFETY: a live string and an out pointer released by `Cf`.
            let status = unsafe { SecRequirementCreateWithString(string.0, 0, &mut parsed.0) };
            assert_eq!(status, 0);
        }
    }

    #[test]
    fn versions_compare_by_number() {
        assert!(at_least("26.11.0", "26.11.0"));
        assert!(at_least("26.11.0.1", "26.11.0"));
        assert!(at_least("26.12", "26.11.0"));
        assert!(at_least("27.1.1", "26.11.0"));
        assert!(at_least("26.11.10", "26.11.9"));
        assert!(!at_least("26.10.31", "26.11.0"));
        assert!(!at_least("26.9", "26.11.0"));
        assert!(!at_least("26.11.0-beta", "26.11.0"));
        assert!(!at_least("", "26.11.0"));
    }

    #[test]
    fn this_release_passes_its_own_floor() {
        // bundle.sh turns the crate version `YY.M.D-N` into the bundle version `YY.M.D.N`.
        let bundle_version = env!("CARGO_PKG_VERSION").replace('-', ".");
        assert!(at_least(&bundle_version, MIN_CLIENT_VERSION));
    }
}
