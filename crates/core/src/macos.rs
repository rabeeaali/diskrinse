//! The few things that need to ask macOS directly.

#![allow(unused_unsafe)]

use objc2::encode::{Encoding, RefEncode};
use objc2::rc::{autoreleasepool, Allocated, Retained};
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_foundation::{NSData, NSDictionary, NSFileManager, NSPoint, NSRect, NSSize, NSString, NSURL};
use serde::Serialize;
use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

// NSWorkspace, NSImage and NSRunningApplication live in AppKit. The GUI links
// it anyway; this keeps tests and examples working too.
#[link(name = "AppKit", kind = "framework")]
extern "C" {}

#[repr(C)]
struct CGImage {
    _opaque: [u8; 0],
}

unsafe impl RefEncode for CGImage {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("CGImage", &[]));
}

/// Move one item to the Trash. Falls back to asking Finder when the item is
/// owned by root (App Store apps), since Finder can prompt for a password.
pub fn trash(path: &Path) -> Result<(), String> {
    match trash_directly(path) {
        Ok(()) => Ok(()),
        Err(first) => finder_trash(&[path]).map_err(|second| format!("{first} ({second})")),
    }
}

/// Move one item to the Trash as the current user, without asking anyone.
pub fn trash_directly(path: &Path) -> Result<(), String> {
    autoreleasepool(|_| unsafe {
        let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
        NSFileManager::defaultManager()
            .trashItemAtURL_resultingItemURL_error(&url, None)
            .map_err(|e| e.localizedDescription().to_string())
    })
}

/// Have Finder move these items to the Trash in one go, so that it asks for
/// an administrator's password once however many there are.
pub fn finder_trash(paths: &[&Path]) -> Result<(), String> {
    // The paths travel as arguments, never spliced into the script.
    let out = Command::new("/usr/bin/osascript")
        .args([
            "-e",
            "on run argv",
            "-e",
            "set doomed to {}",
            "-e",
            "repeat with one in argv",
            "-e",
            "set end of doomed to (POSIX file (contents of one) as alias)",
            "-e",
            "end repeat",
            "-e",
            "tell application \"Finder\" to delete doomed",
            "-e",
            "end run",
            "--",
        ])
        .args(paths)
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// Finder's icon for any file or app, as PNG bytes.
pub fn icon_png(path: &Path, px: u32) -> Option<Vec<u8>> {
    autoreleasepool(|_| unsafe {
        let workspace: Retained<AnyObject> = msg_send![class!(NSWorkspace), sharedWorkspace];
        let ns_path = NSString::from_str(&path.to_string_lossy());
        let image: Retained<AnyObject> = msg_send![&*workspace, iconForFile: &*ns_path];

        let mut rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(px as f64, px as f64));
        let cg: *mut CGImage = msg_send![
            &*image,
            CGImageForProposedRect: &mut rect as *mut NSRect,
            context: Option::<&AnyObject>::None,
            hints: Option::<&AnyObject>::None,
        ];
        if cg.is_null() {
            return None;
        }
        let blank: Allocated<AnyObject> = msg_send![class!(NSBitmapImageRep), alloc];
        let rep: Retained<AnyObject> = msg_send![blank, initWithCGImage: cg];
        let props = NSDictionary::<NSString, AnyObject>::new();
        const PNG: usize = 4; // NSBitmapImageFileTypePNG
        let data: Option<Retained<NSData>> = msg_send![&*rep, representationUsingType: PNG, properties: &*props];
        data.map(|d| d.to_vec())
    })
}

pub fn is_running(bundle_id: &str) -> bool {
    autoreleasepool(|_| unsafe {
        let id = NSString::from_str(bundle_id);
        let apps: Retained<AnyObject> = msg_send![
            class!(NSRunningApplication),
            runningApplicationsWithBundleIdentifier: &*id
        ];
        let count: usize = msg_send![&*apps, count];
        count > 0
    })
}

/// Ask every running copy of an app to quit, the way its Quit command
/// would, and wait for it to go. False if it is still there after `patience`
/// — it is never forced, so a document with unsaved changes keeps its dialog.
pub fn quit(bundle_id: &str, patience: Duration) -> bool {
    autoreleasepool(|_| unsafe {
        let id = NSString::from_str(bundle_id);
        let apps: Retained<AnyObject> = msg_send![
            class!(NSRunningApplication),
            runningApplicationsWithBundleIdentifier: &*id
        ];
        let count: usize = msg_send![&*apps, count];
        for i in 0..count {
            let app: Retained<AnyObject> = msg_send![&*apps, objectAtIndex: i];
            let _: bool = msg_send![&*app, terminate];
        }
    });
    let deadline = Instant::now() + patience;
    while is_running(bundle_id) {
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    true
}

/// Ask the apps that live inside `bundle` — login items, menu bar helpers —
/// to quit, and wait up to `patience` for them to go. They are found by
/// where they run from, so another app's helper with the same identifier is
/// never touched.
pub fn quit_inside(bundle: &Path, patience: Duration) {
    let asked: Vec<libc::pid_t> = autoreleasepool(|_| unsafe {
        let workspace: Retained<AnyObject> = msg_send![class!(NSWorkspace), sharedWorkspace];
        let apps: Retained<AnyObject> = msg_send![&*workspace, runningApplications];
        let count: usize = msg_send![&*apps, count];
        let mut asked = Vec::new();
        for i in 0..count {
            let app: Retained<AnyObject> = msg_send![&*apps, objectAtIndex: i];
            let url: Option<Retained<NSURL>> = msg_send![&*app, bundleURL];
            let Some(path) = url.and_then(|url| url.path()) else { continue };
            let path = path.to_string();
            let path = Path::new(&path);
            if path != bundle && path.starts_with(bundle) {
                let _: bool = msg_send![&*app, terminate];
                let pid: libc::pid_t = msg_send![&*app, processIdentifier];
                asked.push(pid);
            }
        }
        asked
    });
    // Ask the kernel, not AppKit: its list only catches up on the main thread.
    let alive = |pid: &libc::pid_t| unsafe { libc::kill(*pid, 0) == 0 };
    let deadline = Instant::now() + patience;
    while asked.iter().any(alive) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Unload a launch agent of the current user, so that what it runs stops
/// now and not at the next login. Best effort: an agent that was never
/// loaded is not an error.
pub fn stop_launch_agent(plist_path: &Path) {
    let label = plist::Value::from_file(plist_path)
        .ok()
        .and_then(|job| job.as_dictionary()?.get("Label")?.as_string().map(str::to_string))
        .or_else(|| plist_path.file_stem().map(|stem| stem.to_string_lossy().into_owned()));
    let Some(label) = label else { return };
    let target = format!("gui/{}/{label}", unsafe { libc::getuid() });
    let _ = Command::new("/bin/launchctl").args(["bootout", &target]).output();
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Volume {
    pub name: String,
    pub total: u64,
    /// Free right now.
    pub free: u64,
    /// Extra space macOS will hand over on demand (snapshots, evictable
    /// iCloud files). Finder adds this to "available"; `df` does not.
    pub purgeable: u64,
}

pub fn volume(path: &Path) -> Option<Volume> {
    let c_path = CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut st: libc::statfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statfs(c_path.as_ptr(), &mut st) } != 0 {
        return None;
    }
    let block = st.f_bsize as u64;
    let total = st.f_blocks * block;
    let free = st.f_bavail * block;
    let important = important_capacity(path).unwrap_or(free);

    let name = autoreleasepool(|_| unsafe {
        NSFileManager::defaultManager().displayNameAtPath(&NSString::from_str("/")).to_string()
    });
    Some(Volume { name, total, free, purgeable: important.saturating_sub(free) })
}

fn important_capacity(path: &Path) -> Option<u64> {
    autoreleasepool(|_| unsafe {
        let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
        let key = NSString::from_str("NSURLVolumeAvailableCapacityForImportantUsageKey");
        let keys: Retained<AnyObject> = msg_send![class!(NSArray), arrayWithObject: &*key];
        let mut error: *mut AnyObject = std::ptr::null_mut();
        let values: Option<Retained<AnyObject>> = msg_send![&*url, resourceValuesForKeys: &*keys, error: &mut error];
        let number: Option<Retained<AnyObject>> = msg_send![&*values?, objectForKey: &*key];
        let bytes: i64 = msg_send![&*number?, longLongValue];
        u64::try_from(bytes).ok()
    })
}

/// Whether this process has Full Disk Access. There is no API for it; the
/// accepted probe is to read a folder only FDA unlocks.
pub fn full_disk_access(home: &Path) -> bool {
    std::fs::read_dir(home.join("Library/Application Support/com.apple.TCC")).is_ok()
}

pub fn open_full_disk_access_settings() {
    let _ = Command::new("/usr/bin/open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles")
        .spawn();
}

pub fn reveal_in_finder(path: &Path) {
    let _ = Command::new("/usr/bin/open").arg("-R").arg(path).spawn();
}
