//! The mounted volumes a person would pick, from `NSFileManager.mountedVolumeURLs`.
//!
//! Hidden and unbrowsable volumes are left out: the APFS system volumes (Preboot, VM, Update,
//! xarts, Hardware) and `/System/Volumes/Data`, which is the same disk as `/`.

use std::path::PathBuf;

use objc2::rc::{Retained, autoreleasepool};
use objc2_foundation::{
    NSArray, NSFileManager, NSNumber, NSString, NSURL, NSURLResourceKey,
    NSURLVolumeAvailableCapacityKey, NSURLVolumeIsBrowsableKey, NSURLVolumeIsInternalKey,
    NSURLVolumeIsRootFileSystemKey, NSURLVolumeLocalizedNameKey, NSURLVolumeTotalCapacityKey,
    NSVolumeEnumerationOptions,
};

/// A mounted volume as the picker lists it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct MountedVolume {
    /// The name Finder shows, such as "Macintosh HD".
    pub name: String,
    pub mount_point: PathBuf,
    pub capacity: u64,
    /// Available to the user, as `statfs` reports it.
    pub free: u64,
    pub internal: bool,
}

impl MountedVolume {
    pub fn used(&self) -> u64 {
        self.capacity.saturating_sub(self.free)
    }
}

/// The browsable mounted volumes: the startup volume first, then internal ones, then the rest,
/// each group by name.
pub fn mounted() -> Vec<MountedVolume> {
    autoreleasepool(|_| {
        // SAFETY: the keys are immutable NSString constants of Foundation.
        let keys: [&NSURLResourceKey; 6] = unsafe {
            [
                NSURLVolumeLocalizedNameKey,
                NSURLVolumeTotalCapacityKey,
                NSURLVolumeAvailableCapacityKey,
                NSURLVolumeIsBrowsableKey,
                NSURLVolumeIsInternalKey,
                NSURLVolumeIsRootFileSystemKey,
            ]
        };
        let keys = NSArray::from_slice(&keys);
        let urls = NSFileManager::defaultManager()
            .mountedVolumeURLsIncludingResourceValuesForKeys_options(
                Some(&keys),
                NSVolumeEnumerationOptions::SkipHiddenVolumes,
            );
        let mut volumes: Vec<(bool, MountedVolume)> = urls
            .map(|urls| urls.iter().filter_map(|url| read(&url, &keys)).collect())
            .unwrap_or_default();
        volumes.sort_by(|(a_root, a), (b_root, b)| {
            b_root
                .cmp(a_root)
                .then(b.internal.cmp(&a.internal))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        volumes.into_iter().map(|(_, volume)| volume).collect()
    })
}

/// One volume and whether it is the startup volume, or `None` when it isn't browsable.
fn read(url: &NSURL, keys: &NSArray<NSURLResourceKey>) -> Option<(bool, MountedVolume)> {
    let values = url.resourceValuesForKeys_error(keys).ok()?;
    let key = |index: usize| keys.objectAtIndex(index);
    let number = |index: usize| -> Option<Retained<NSNumber>> {
        values
            .objectForKey(&key(index))?
            .downcast::<NSNumber>()
            .ok()
    };
    let flag = |index: usize| number(index).is_some_and(|value| value.as_bool());
    if !flag(3) {
        return None;
    }
    let mount_point = PathBuf::from(url.path()?.to_string());
    let name = values
        .objectForKey(&key(0))
        .and_then(|name| name.downcast::<NSString>().ok())
        .map(|name| name.to_string())
        .unwrap_or_else(|| mount_point.display().to_string());
    Some((
        flag(5),
        MountedVolume {
            name,
            mount_point,
            capacity: number(1).map_or(0, |value| value.as_u64()),
            free: number(2).map_or(0, |value| value.as_u64()),
            internal: flag(4),
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_startup_volume_comes_first_and_the_data_volume_is_left_out() {
        let volumes = mounted();
        let first = volumes.first().expect("the startup volume is mounted");
        assert_eq!(first.mount_point, PathBuf::from("/"));
        assert!(first.capacity > first.free && first.free > 0, "{first:?}");
        assert!(
            volumes
                .iter()
                .all(|volume| !volume.mount_point.starts_with("/System/Volumes")),
            "{volumes:?}"
        );
    }
}
