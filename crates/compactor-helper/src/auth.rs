//! The admin password for every Apply of decision 0010: the right the helper checks before it
//! deletes, the app's prompt for it, and the helper's check of what the app sent.
//!
//! The app asks with [`Authorization::ask`], which shows macOS's own password or Touch ID
//! prompt, and sends the [`ExternalForm`] of the answer with each delete request of that Apply.
//! The helper turns the form back into an authorization with [`authorized`] and checks the right
//! without asking again. Dropping the app's [`Authorization`] destroys the right, so a form
//! works for one Apply only.

use std::ffi::{CStr, c_char, c_void};

use crate::trust::{CFTypeRef, Cf, cf_string};

/// The right the helper checks before a delete. Under the `test-trust` feature it is
/// `system.burn`, a right of the class `allow` that every Mac has: the trust test then gets it
/// without a prompt and never writes the authorization database.
#[cfg(not(feature = "test-trust"))]
pub const RIGHT: &CStr = c"com.coderscantina.compactor.delete";
#[cfg(feature = "test-trust")]
pub const RIGHT: &CStr = c"system.burn";

/// What the prompt says, as the authorization database stores it for the right.
const PROMPT: &str = "Compactor wants to delete items that belong to the system or other users.";

/// `kAuthorizationExternalFormLength`.
pub const EXTERNAL_FORM_LEN: usize = 32;

/// An authorization as bytes another process can turn back into it: a handle in `authd`, not
/// the password or the right.
pub type ExternalForm = [u8; EXTERNAL_FORM_LEN];

type AuthorizationRef = *mut c_void;
type OSStatus = i32;

const FLAG_DEFAULTS: u32 = 0;
const FLAG_INTERACTION_ALLOWED: u32 = 1 << 0;
const FLAG_EXTEND_RIGHTS: u32 = 1 << 1;
const FLAG_DESTROY_RIGHTS: u32 = 1 << 3;
const FLAG_PRE_AUTHORIZE: u32 = 1 << 4;

/// `errAuthorizationDenied`: the password was wrong too often, or isn't an administrator's.
pub const DENIED: OSStatus = -60005;
/// `errAuthorizationCanceled`: the user closed the prompt.
pub const CANCELED: OSStatus = -60006;
/// `errAuthorizationInternal`, for a Core Foundation object that wasn't made.
const INTERNAL: OSStatus = -60008;

/// `AuthorizationItem`.
#[repr(C)]
struct Item {
    name: *const c_char,
    value_length: usize,
    value: *mut c_void,
    flags: u32,
}

/// `AuthorizationItemSet`, which `AuthorizationRights` is.
#[repr(C)]
struct ItemSet {
    count: u32,
    items: *mut Item,
}

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    fn AuthorizationCreate(
        rights: *const ItemSet,
        environment: *const ItemSet,
        flags: u32,
        authorization: *mut AuthorizationRef,
    ) -> OSStatus;
    fn AuthorizationCopyRights(
        authorization: AuthorizationRef,
        rights: *const ItemSet,
        environment: *const ItemSet,
        flags: u32,
        authorized: *mut *mut ItemSet,
    ) -> OSStatus;
    fn AuthorizationFree(authorization: AuthorizationRef, flags: u32) -> OSStatus;
    fn AuthorizationMakeExternalForm(
        authorization: AuthorizationRef,
        form: *mut ExternalForm,
    ) -> OSStatus;
    fn AuthorizationCreateFromExternalForm(
        form: *const ExternalForm,
        authorization: *mut AuthorizationRef,
    ) -> OSStatus;
    fn AuthorizationRightGet(right: *const c_char, definition: *mut CFTypeRef) -> OSStatus;
    fn AuthorizationRightSet(
        authorization: AuthorizationRef,
        right: *const c_char,
        definition: CFTypeRef,
        description: CFTypeRef,
        bundle: CFTypeRef,
        table: CFTypeRef,
    ) -> OSStatus;
    fn AuthorizationRightRemove(authorization: AuthorizationRef, right: *const c_char) -> OSStatus;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFTypeDictionaryKeyCallBacks: u8;
    static kCFTypeDictionaryValueCallBacks: u8;
    static kCFBooleanTrue: CFTypeRef;
    static kCFBooleanFalse: CFTypeRef;
    fn CFDictionaryCreate(
        allocator: CFTypeRef,
        keys: *const CFTypeRef,
        values: *const CFTypeRef,
        count: isize,
        key_callbacks: *const u8,
        value_callbacks: *const u8,
    ) -> CFTypeRef;
}

/// Why the app didn't get the right.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AskError {
    /// The user closed the prompt.
    Cancelled,
    /// The password was wrong too often, or isn't an administrator's.
    Denied,
    /// The Security framework's status code for anything else.
    Failed(OSStatus),
}

/// An authorization this process created, with its external form. Dropping it destroys its
/// rights, so the form stops working in the helper too.
pub struct Authorization {
    raw: AuthorizationRef,
    form: ExternalForm,
}

// SAFETY: an AuthorizationRef is a handle to state in `authd`; the calls made on it are thread
// safe, and only `Drop` frees it.
unsafe impl Send for Authorization {}

impl Authorization {
    /// Gets [`RIGHT`] for one Apply. macOS shows its password or Touch ID prompt, so this
    /// blocks until the user answers: call it off the main thread.
    pub fn ask() -> Result<Authorization, AskError> {
        Authorization::get(
            RIGHT,
            FLAG_INTERACTION_ALLOWED | FLAG_EXTEND_RIGHTS | FLAG_PRE_AUTHORIZE,
        )
    }

    fn get(right: &CStr, flags: u32) -> Result<Authorization, AskError> {
        let mut raw = std::ptr::null_mut();
        // SAFETY: no rights, no environment; `raw` is written on success.
        let status = unsafe {
            AuthorizationCreate(std::ptr::null(), std::ptr::null(), FLAG_DEFAULTS, &mut raw)
        };
        if status != 0 {
            return Err(AskError::Failed(status));
        }
        let mut authorization = Authorization {
            raw,
            form: [0; EXTERNAL_FORM_LEN],
        };
        match copy_right(raw, right, flags) {
            0 => {}
            CANCELED => return Err(AskError::Cancelled),
            DENIED => return Err(AskError::Denied),
            status => return Err(AskError::Failed(status)),
        }
        // SAFETY: a live authorization and room for its form.
        let status = unsafe { AuthorizationMakeExternalForm(raw, &mut authorization.form) };
        if status != 0 {
            return Err(AskError::Failed(status));
        }
        Ok(authorization)
    }

    /// What the delete requests of this Apply carry.
    pub fn external_form(&self) -> &ExternalForm {
        &self.form
    }
}

impl Drop for Authorization {
    fn drop(&mut self) {
        // SAFETY: this side created the reference and frees it once.
        unsafe { AuthorizationFree(self.raw, FLAG_DESTROY_RIGHTS) };
    }
}

/// Asks `authd` whether `authorization` holds `right`, with `flags`.
fn copy_right(authorization: AuthorizationRef, right: &CStr, flags: u32) -> OSStatus {
    let mut item = Item {
        name: right.as_ptr(),
        value_length: 0,
        value: std::ptr::null_mut(),
        flags: 0,
    };
    let rights = ItemSet {
        count: 1,
        items: &mut item,
    };
    // SAFETY: a live authorization and one item that outlives the call; no copy of the
    // granted rights is asked for.
    unsafe {
        AuthorizationCopyRights(
            authorization,
            &rights,
            std::ptr::null(),
            flags,
            std::ptr::null_mut(),
        )
    }
}

/// Whether `form` is a live authorization that holds [`RIGHT`], checked without a prompt. The
/// helper's own reference is freed before this returns; the rights stay with the app's.
pub fn authorized(form: &ExternalForm) -> bool {
    holds(form, RIGHT)
}

fn holds(form: &ExternalForm, right: &CStr) -> bool {
    let mut raw = std::ptr::null_mut();
    // SAFETY: 32 bytes of form; `raw` is written on success.
    if unsafe { AuthorizationCreateFromExternalForm(form, &mut raw) } != 0 {
        return false;
    }
    let status = copy_right(raw, right, FLAG_EXTEND_RIGHTS);
    // SAFETY: the reference made above. Without destroying rights: they belong to the app's
    // authorization, which later requests of the same Apply still use.
    unsafe { AuthorizationFree(raw, FLAG_DEFAULTS) };
    status == 0
}

/// Whether the authorization database has [`RIGHT`]. Without it `authd` would use its default
/// rule, whose admin credentials are shared for five minutes.
pub fn right_exists() -> bool {
    let mut definition = Cf(std::ptr::null());
    // SAFETY: a NUL-terminated name; the definition is released by `Cf`.
    unsafe { AuthorizationRightGet(RIGHT.as_ptr(), &mut definition.0) == 0 }
}

/// Writes [`RIGHT`] into the authorization database, see [`definition`]. Root writes it without
/// a prompt. Anyone may add a right, so the helper writes its own over whatever was there.
/// Does nothing under `test-trust`.
pub fn register_right() -> Result<(), OSStatus> {
    if cfg!(feature = "test-trust") {
        return Ok(());
    }
    let definition = definition()?;
    let prompt = string(PROMPT)?;
    with_authorization(|authorization| {
        // SAFETY: a live authorization, a NUL-terminated name and live CF objects; no bundle
        // or table, so the prompt text is the description itself.
        unsafe {
            AuthorizationRightSet(
                authorization,
                RIGHT.as_ptr(),
                definition.0,
                prompt.0,
                std::ptr::null(),
                std::ptr::null(),
            )
        }
    })
}

/// The right's rule: `authenticate-admin`, an administrator's password, but not shared with
/// other authorizations and with no timeout. The credential then lives exactly as long as the
/// app's authorization for one Apply, so the helper's check needs no second prompt and the
/// next Apply asks again. `authenticate-admin` itself is shared with a timeout of 0, which
/// would let any process of the session reuse it, and can't be checked again in the helper.
fn definition() -> Result<Cf, OSStatus> {
    let (user, admin) = (string("user")?, string("admin")?);
    // SAFETY: the booleans are static constants.
    let (yes, no) = unsafe { (kCFBooleanTrue, kCFBooleanFalse) };
    let pairs: [(&str, CFTypeRef); 6] = [
        ("class", user.0),
        ("group", admin.0),
        ("authenticate-user", yes),
        ("shared", no),
        // The helper runs as root: with this, root would pass without the app's password.
        ("allow-root", no),
        ("session-owner", no),
    ];
    let keys = pairs
        .iter()
        .map(|(key, _)| string(key))
        .collect::<Result<Vec<_>, _>>()?;
    let keys: Vec<CFTypeRef> = keys.iter().map(|key| key.0).collect();
    let values: Vec<CFTypeRef> = pairs.iter().map(|(_, value)| *value).collect();
    // SAFETY: as many keys as values, all live CF objects; the dictionary retains them.
    let definition = Cf(unsafe {
        CFDictionaryCreate(
            std::ptr::null(),
            keys.as_ptr(),
            values.as_ptr(),
            keys.len() as isize,
            &raw const kCFTypeDictionaryKeyCallBacks,
            &raw const kCFTypeDictionaryValueCallBacks,
        )
    });
    if definition.0.is_null() {
        return Err(INTERNAL);
    }
    Ok(definition)
}

/// Removes [`RIGHT`] from the authorization database, when the helper is unregistered. macOS
/// asks for an administrator's password unless the caller is root, so this blocks until the
/// user answers. Does nothing under `test-trust`.
pub fn remove_right() -> Result<(), OSStatus> {
    if cfg!(feature = "test-trust") {
        return Ok(());
    }
    // SAFETY: a live authorization and a NUL-terminated name.
    with_authorization(|authorization| unsafe {
        AuthorizationRightRemove(authorization, RIGHT.as_ptr())
    })
}

/// Runs `call` with an empty authorization of this process, freed afterwards.
fn with_authorization(call: impl FnOnce(AuthorizationRef) -> OSStatus) -> Result<(), OSStatus> {
    let mut raw = std::ptr::null_mut();
    // SAFETY: no rights, no environment; `raw` is written on success.
    let status =
        unsafe { AuthorizationCreate(std::ptr::null(), std::ptr::null(), FLAG_DEFAULTS, &mut raw) };
    if status != 0 {
        return Err(status);
    }
    let status = call(raw);
    // SAFETY: created above, freed once.
    unsafe { AuthorizationFree(raw, FLAG_DESTROY_RIGHTS) };
    if status == 0 { Ok(()) } else { Err(status) }
}

fn string(text: &str) -> Result<Cf, OSStatus> {
    cf_string(text).map_err(|_| INTERNAL)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFDictionaryGetCount(dictionary: CFTypeRef) -> isize;
        fn CFDictionaryGetValue(dictionary: CFTypeRef, key: CFTypeRef) -> CFTypeRef;
    }

    /// `system.burn` is of the class `allow`: a fresh authorization gets it without a prompt,
    /// so the check can be shown to pass and to refuse without a password.
    const ALLOWED: &CStr = c"system.burn";

    fn allowed() -> Authorization {
        Authorization::get(ALLOWED, FLAG_EXTEND_RIGHTS).unwrap()
    }

    #[test]
    fn a_live_external_form_passes_the_check() {
        let authorization = allowed();
        assert!(holds(authorization.external_form(), ALLOWED));
        // The helper's check frees only its own reference: the next request still passes.
        assert!(holds(authorization.external_form(), ALLOWED));
    }

    #[test]
    fn a_malformed_forged_or_freed_external_form_is_refused() {
        assert!(!holds(&[0; EXTERNAL_FORM_LEN], ALLOWED));
        assert!(!holds(&[0xa5; EXTERNAL_FORM_LEN], ALLOWED));
        let authorization = allowed();
        let mut forged = *authorization.external_form();
        forged[0] ^= 1;
        assert!(!holds(&forged, ALLOWED));
        let form = *authorization.external_form();
        drop(authorization);
        assert!(
            !holds(&form, ALLOWED),
            "the app's drop ends the authorization"
        );
    }

    #[test]
    fn the_right_asks_an_admin_and_never_passes_root_or_shares() {
        let definition = definition().unwrap();
        let value = |key: &str| {
            let key = string(key).unwrap();
            // SAFETY: a live dictionary and key; the value is borrowed from the dictionary.
            unsafe { CFDictionaryGetValue(definition.0, key.0) }
        };
        // SAFETY: the dictionary is live; the booleans are static.
        unsafe {
            assert_eq!(CFDictionaryGetCount(definition.0), 6);
            assert_eq!(value("allow-root"), kCFBooleanFalse);
            assert_eq!(value("shared"), kCFBooleanFalse);
            assert_eq!(value("authenticate-user"), kCFBooleanTrue);
        }
        assert!(value("timeout").is_null());
    }
}
