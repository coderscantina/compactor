//! Volume figures for the window header and the "Not accounted for" row.

use std::ffi::{CStr, OsStr, c_void};
use std::io;
use std::mem::MaybeUninit;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use crate::attr::c_path;

/// The data volume that `/` joins through firmlinks.
const DATA_VOLUME: &str = "/System/Volumes/Data";

/// The figures of the volume a path lives on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Volume {
    pub mount_point: PathBuf,
    pub capacity: u64,
    pub used: u64,
    /// Available to the user.
    pub free: u64,
    /// Space macOS can free on demand: available for important usage minus `free`. `None` when
    /// the volume doesn't report it.
    pub purgeable: Option<u64>,
}

impl Volume {
    /// Reads the figures of the volume `path` lives on from the volume's own attributes. On APFS
    /// `used` is the volume's, not the container's, and `capacity` is what the volume can grow to.
    /// For `/` `used` adds the data volume, since a scan of `/` reaches it through firmlinks.
    pub fn of(path: &Path) -> io::Result<Volume> {
        let mount = mount_point(path)?;
        let mut volume = figures(&mount)?;
        if mount == Path::new("/")
            && mount_point(Path::new(DATA_VOLUME)).is_ok_and(|data| data == Path::new(DATA_VOLUME))
        {
            volume.used += figures(Path::new(DATA_VOLUME))?.used;
        }
        volume.purgeable = important_capacity(&mount).map(|c| c.saturating_sub(volume.free));
        Ok(volume)
    }
}

/// The mount point `statfs` reports for `path`.
fn mount_point(path: &Path) -> io::Result<PathBuf> {
    let stat = statfs(path)?;
    // SAFETY: statfs NUL terminates f_mntonname.
    let name = unsafe { CStr::from_ptr(stat.f_mntonname.as_ptr()) };
    Ok(PathBuf::from(OsStr::from_bytes(name.to_bytes())))
}

/// Whether the file system `path` lives on can reach one directory at two paths, as HFS+
/// directory hard links do. APFS has none, and the scan never leaves the root's volume, so an
/// APFS scan needs no record of the directories it read. Unknown file systems may.
pub(crate) fn has_directory_links(path: &Path) -> bool {
    statfs(path).map_or(true, |stat| {
        // SAFETY: statfs NUL terminates f_fstypename.
        let name = unsafe { CStr::from_ptr(stat.f_fstypename.as_ptr()) };
        name.to_bytes() != b"apfs"
    })
}

fn statfs(path: &Path) -> io::Result<libc::statfs> {
    let path = c_path(path)?;
    let mut stat = MaybeUninit::<libc::statfs>::uninit();
    // SAFETY: `path` is NUL terminated and `stat` is a valid out pointer.
    if unsafe { libc::statfs(path.as_ptr(), stat.as_mut_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: statfs succeeded, so it filled the struct.
    Ok(unsafe { stat.assume_init() })
}

/// Capacity, used and free of the volume mounted at `mount_point`, from `getattrlist`.
fn figures(mount_point: &Path) -> io::Result<Volume> {
    let path = c_path(mount_point)?;
    let mut attrs = libc::attrlist {
        bitmapcount: libc::ATTR_BIT_MAP_COUNT,
        reserved: 0,
        commonattr: libc::ATTR_CMN_RETURNED_ATTRS,
        volattr: libc::ATTR_VOL_INFO
            | libc::ATTR_VOL_SIZE
            | libc::ATTR_VOL_SPACEFREE
            | libc::ATTR_VOL_SPACEAVAIL
            | libc::ATTR_VOL_SPACEUSED,
        dirattr: 0,
        fileattr: 0,
        forkattr: 0,
    };
    // Length, returned attribute set, then four off_t in bit order.
    let mut buf = [0u8; 4 + 20 + 4 * 8];
    // SAFETY: `path` is NUL terminated, `attrs` and `buf` are valid for the call.
    let result = unsafe {
        libc::getattrlist(
            path.as_ptr(),
            (&raw mut attrs).cast(),
            buf.as_mut_ptr().cast(),
            buf.len(),
            libc::FSOPT_PACK_INVAL_ATTRS,
        )
    };
    if result != 0 {
        return Err(io::Error::last_os_error());
    }
    let returned = u32::from_ne_bytes(buf[8..12].try_into().expect("4 bytes"));
    let field = |index: usize, bit: u32| {
        let at = 24 + index * 8;
        (returned & bit != 0)
            .then(|| i64::from_ne_bytes(buf[at..at + 8].try_into().expect("8 bytes")))
            .map(|value| u64::try_from(value).unwrap_or(0))
    };
    let capacity = field(0, libc::ATTR_VOL_SIZE).unwrap_or(0);
    let free_blocks = field(1, libc::ATTR_VOL_SPACEFREE).unwrap_or(0);
    Ok(Volume {
        mount_point: mount_point.to_owned(),
        capacity,
        used: field(3, libc::ATTR_VOL_SPACEUSED)
            .unwrap_or_else(|| capacity.saturating_sub(free_blocks)),
        free: field(2, libc::ATTR_VOL_SPACEAVAIL).unwrap_or(0),
        purgeable: None,
    })
}

type CFTypeRef = *const c_void;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFURLVolumeAvailableCapacityForImportantUsageKey: CFTypeRef;
    fn CFURLCreateFromFileSystemRepresentation(
        allocator: CFTypeRef,
        buffer: *const u8,
        length: isize,
        is_directory: u8,
    ) -> CFTypeRef;
    fn CFURLCopyResourcePropertyForKey(
        url: CFTypeRef,
        key: CFTypeRef,
        value: *mut CFTypeRef,
        error: *mut CFTypeRef,
    ) -> u8;
    fn CFGetTypeID(cf: CFTypeRef) -> usize;
    fn CFNumberGetTypeID() -> usize;
    fn CFNumberGetValue(number: CFTypeRef, kind: isize, value: *mut c_void) -> u8;
    fn CFRelease(cf: CFTypeRef);
}

/// `NSURLVolumeAvailableCapacityForImportantUsageKey`: free space plus what macOS would purge
/// for an important write.
fn important_capacity(path: &Path) -> Option<u64> {
    const SINT64: isize = 4;
    let bytes = path.as_os_str().as_bytes();
    // SAFETY: plain CoreFoundation calls. Every object created or copied here is released once.
    unsafe {
        let url = CFURLCreateFromFileSystemRepresentation(
            std::ptr::null(),
            bytes.as_ptr(),
            isize::try_from(bytes.len()).ok()?,
            1,
        );
        if url.is_null() {
            return None;
        }
        let mut value: CFTypeRef = std::ptr::null();
        let found = CFURLCopyResourcePropertyForKey(
            url,
            kCFURLVolumeAvailableCapacityForImportantUsageKey,
            &raw mut value,
            std::ptr::null_mut(),
        );
        CFRelease(url);
        if found == 0 || value.is_null() {
            return None;
        }
        let mut capacity = 0i64;
        let ok = CFGetTypeID(value) == CFNumberGetTypeID()
            && CFNumberGetValue(value, SINT64, (&raw mut capacity).cast()) != 0;
        CFRelease(value);
        ok.then(|| u64::try_from(capacity).ok()).flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_apfs_rules_out_directory_links() {
        assert!(
            !has_directory_links(&std::env::temp_dir()),
            "the temp folder is on APFS"
        );
        assert!(has_directory_links(Path::new("/dev")));
        assert!(has_directory_links(Path::new("/no/such/path")));
    }

    #[test]
    fn root_volume_has_figures() {
        let started = std::time::Instant::now();
        let volume = Volume::of(Path::new("/Users")).unwrap();
        eprintln!("{volume:?} in {:?}", started.elapsed());
        assert_eq!(volume.mount_point, Path::new(DATA_VOLUME));
        assert!(volume.used > 0 && volume.used < volume.capacity);
        assert!(volume.free > 0 && volume.free < volume.capacity);
        assert!(volume.purgeable.is_some());
        let root = Volume::of(Path::new("/")).unwrap();
        eprintln!("{root:?}");
        assert!(root.used > volume.used);
    }
}
