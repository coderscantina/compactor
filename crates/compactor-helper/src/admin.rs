//! Whether the user behind a request is an administrator. The helper answers only them: the
//! signature checks prove which code is calling, not which person, and every local account can
//! run the app.

use std::ffi::{CStr, c_char};

/// The group macOS gives administrators.
const ADMIN: &CStr = c"admin";
/// Room for the groups of one user. `getgrouplist` says when it needs more.
const GROUPS: usize = 64;
/// More groups than any real account has. A list this long is refused.
const MAX_GROUPS: usize = 64 * 1024;
/// Room for the strings of one `passwd` or `group` entry.
const BUFFER: usize = 16 * 1024;

/// Whether the user with this id is a member of the group `admin`, by the user's own groups as
/// the directory services list them. An unknown user is not.
pub fn is_admin(uid: libc::uid_t) -> bool {
    let (Some(admin), Some((name, primary))) = (admin_gid(), user(uid)) else {
        return false;
    };
    groups(&name, primary).is_some_and(|groups| groups.contains(&admin))
}

fn admin_gid() -> Option<libc::gid_t> {
    let mut group = std::mem::MaybeUninit::<libc::group>::uninit();
    let mut buffer = vec![0 as c_char; BUFFER];
    let mut found = std::ptr::null_mut();
    // SAFETY: every pointer is valid for its size; the result points into `group`.
    let result = unsafe {
        libc::getgrnam_r(
            ADMIN.as_ptr(),
            group.as_mut_ptr(),
            buffer.as_mut_ptr(),
            buffer.len(),
            &mut found,
        )
    };
    // SAFETY: on success with a result, getgrnam_r filled `group`.
    (result == 0 && !found.is_null()).then(|| unsafe { group.assume_init() }.gr_gid)
}

/// The user's name and primary group.
fn user(uid: libc::uid_t) -> Option<(Vec<u8>, libc::gid_t)> {
    let mut entry = std::mem::MaybeUninit::<libc::passwd>::uninit();
    let mut buffer = vec![0 as c_char; BUFFER];
    let mut found = std::ptr::null_mut();
    // SAFETY: every pointer is valid for its size; the result points into `entry` and `buffer`.
    let result = unsafe {
        libc::getpwuid_r(
            uid,
            entry.as_mut_ptr(),
            buffer.as_mut_ptr(),
            buffer.len(),
            &mut found,
        )
    };
    if result != 0 || found.is_null() {
        return None;
    }
    // SAFETY: getpwuid_r filled `entry`, and its name lives in `buffer`, which is still alive.
    unsafe {
        let entry = entry.assume_init();
        if entry.pw_name.is_null() {
            return None;
        }
        Some((
            CStr::from_ptr(entry.pw_name).to_bytes_with_nul().to_vec(),
            entry.pw_gid,
        ))
    }
}

/// Every group of the user `name` (NUL-terminated), nested groups included.
fn groups(name: &[u8], primary: libc::gid_t) -> Option<Vec<libc::gid_t>> {
    let mut room = GROUPS;
    while room <= MAX_GROUPS {
        let mut groups = vec![0 as libc::c_int; room];
        let mut count = room as libc::c_int;
        // SAFETY: a NUL-terminated name and a buffer of `count` ints.
        let result = unsafe {
            libc::getgrouplist(
                name.as_ptr().cast(),
                primary as libc::c_int,
                groups.as_mut_ptr(),
                &mut count,
            )
        };
        if result == 0 {
            groups.truncate(usize::try_from(count).ok()?);
            return Some(groups.into_iter().map(|gid| gid as libc::gid_t).collect());
        }
        room *= 4;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_current_user_is_an_admin_exactly_when_id_says_so() {
        // SAFETY: getuid has no preconditions.
        let uid = unsafe { libc::getuid() };
        let output = std::process::Command::new("/usr/bin/id")
            .arg("-Gn")
            .output()
            .unwrap();
        let listed = String::from_utf8(output.stdout).unwrap();
        let admin = listed.split_whitespace().any(|group| group == "admin");
        assert_eq!(is_admin(uid), admin);
        assert!(is_admin(0), "root is in the admin group on macOS");
    }

    #[test]
    fn unknown_and_service_users_are_not_admins() {
        // No account has this id.
        assert!(!is_admin(4_000_000_000));
        // `nobody` (-2) exists on every Mac and is in no admin group.
        assert!(!is_admin(-2i32 as libc::uid_t));
    }
}
