//! Names for the simulator folders under `~/Library/Developer/CoreSimulator/Devices`, which are
//! UUIDs. A row of one shows the device and its OS as a quiet note, such as
//! `iPhone 15 Pro · iOS 17.2`, read from the folder's `device.plist` the first time the row is
//! drawn and kept for the life of the app.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use compactor_scan::{Entry, Kind};
use gpui::{App, SharedString};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_foundation::{NSDictionary, NSString};

use crate::scan_window::Decoration;

thread_local! {
    /// What each simulator folder's `device.plist` said, `None` when it couldn't be read.
    static NAMES: RefCell<HashMap<PathBuf, Option<SharedString>>> = RefCell::default();
}

/// The decorator: a simulator folder gets its device's name and OS as its note.
pub fn decorate(entry: Entry<'_>, decoration: &mut Decoration, _: &App) {
    if entry.kind() != Kind::Directory || !is_uuid(entry.name().as_encoded_bytes()) {
        return;
    }
    let Some(path) = entry.path() else {
        return;
    };
    let devices = crate::prefs::home().join("Library/Developer/CoreSimulator/Devices");
    if path.parent() != Some(devices.as_path()) {
        return;
    }
    decoration.note = NAMES.with_borrow_mut(|names| {
        names
            .entry(path)
            .or_insert_with_key(|path| read(&path.join("device.plist")))
            .clone()
    });
}

/// `8-4-4-4-12` hex digits, as CoreSimulator names its devices.
fn is_uuid(name: &[u8]) -> bool {
    name.len() == 36
        && name.iter().enumerate().all(|(index, byte)| match index {
            8 | 13 | 18 | 23 => *byte == b'-',
            _ => byte.is_ascii_hexdigit(),
        })
}

/// The device's name and OS from a `device.plist`, XML or binary.
fn read(plist: &Path) -> Option<SharedString> {
    let path = NSString::from_str(plist.to_str()?);
    // Deprecated for the URL variant with an error, which says no more here.
    #[allow(deprecated)]
    // SAFETY: `path` is a valid NSString; the method returns nil for a missing or invalid file.
    let dictionary: Retained<NSDictionary<NSString, AnyObject>> =
        unsafe { NSDictionary::dictionaryWithContentsOfFile(&path) }?;
    let string = |key: &str| {
        dictionary
            .objectForKey(&NSString::from_str(key))
            .and_then(|object| object.downcast::<NSString>().ok())
            .map(|value| value.to_string())
    };
    let name = string("name")?;
    Some(match string("runtime").as_deref().and_then(runtime) {
        Some(runtime) => format!("{name} · {runtime}").into(),
        None => name.into(),
    })
}

/// `com.apple.CoreSimulator.SimRuntime.iOS-17-2` as `iOS 17.2`.
fn runtime(id: &str) -> Option<String> {
    let rest = id.strip_prefix("com.apple.CoreSimulator.SimRuntime.")?;
    let (os, version) = rest.split_once('-')?;
    Some(format!("{os} {}", version.replace('-', ".")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_folders_are_uuids() {
        assert!(is_uuid(b"0A1B2C3D-4E5F-6789-ABCD-EF0123456789"));
        assert!(!is_uuid(b"device_set.plist"));
        assert!(!is_uuid(b"0A1B2C3D-4E5F-6789-ABCD-EF012345678G"));
    }

    #[test]
    fn a_device_plist_gives_name_and_os() {
        assert_eq!(
            runtime("com.apple.CoreSimulator.SimRuntime.iOS-17-2").as_deref(),
            Some("iOS 17.2")
        );
        assert_eq!(runtime("something.else"), None);

        let dir = tempfile::tempdir().unwrap();
        let plist = dir.path().join("device.plist");
        std::fs::write(
            &plist,
            r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>name</key><string>iPhone 15 Pro</string>
<key>runtime</key><string>com.apple.CoreSimulator.SimRuntime.iOS-17-2</string>
</dict></plist>"#,
        )
        .unwrap();
        assert_eq!(read(&plist).as_deref(), Some("iPhone 15 Pro · iOS 17.2"));
        assert_eq!(read(&dir.path().join("missing.plist")), None);
    }
}
