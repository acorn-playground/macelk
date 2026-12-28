//! Snapshots, save state files and rewinding.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use elk_core::machine::Electron;
use elk_core::state::electron_state::RestoreError;
use elk_core::state::save_state_file::FileError;
use elk_core::state::{Rewinder, SaveStateFile, Snapshot};

use crate::machine::Date;
use crate::support::{Bytes, from_raw, into_raw, slice, slice_mut};
use crate::wire::WireConfiguration;

/// 0, or why not: 1 it's another version's (`version`), 2 the expansions are different, 3 it's damaged.
fn restore_error(result: Result<(), RestoreError>, version: &mut i64) -> i32 {
    match result {
        Ok(()) => 0,
        Err(RestoreError::UnsupportedVersion(v)) => {
            *version = v;
            1
        }
        Err(RestoreError::DifferentExpansions) => 2,
        Err(RestoreError::Damaged) => 3,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_machine_snapshot(m: &Electron) -> *mut Snapshot {
    into_raw(m.snapshot())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_snapshot_free(snapshot: *mut Snapshot) {
    drop(unsafe { from_raw(snapshot) });
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_snapshot_current_version() -> i64 {
    Snapshot::CURRENT_VERSION
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_snapshot_version(snapshot: &Snapshot) -> i64 {
    snapshot.version
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_snapshot_cycles(snapshot: &Snapshot) -> u64 {
    snapshot.cycles
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_snapshot_has_tape(snapshot: &Snapshot) -> bool {
    snapshot.has_tape()
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_machine_restore(m: &mut Electron, snapshot: &Snapshot, version: &mut i64) -> i32 {
    restore_error(m.restore(snapshot), version)
}

// MARK: Save state files

/// Captures a machine, `created` seconds after 1970 began.
#[unsafe(no_mangle)]
pub extern "C" fn elk_file_new(m: &Electron, created: f64) -> *mut SaveStateFile {
    let created = UNIX_EPOCH + Duration::try_from_secs_f64(created).unwrap_or_default();
    into_raw(SaveStateFile::new(m, created.into()))
}

/// Reads a file; null, with an error, if it isn't one: `status` 1 if it's not a save state, 2 if it can't be read.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_file_read(
    data: *const u8,
    length: usize,
    status: &mut i32,
    error: *mut Bytes,
) -> *mut SaveStateFile {
    match SaveStateFile::read(unsafe { slice(data, length) }) {
        Ok(file) => {
            *status = 0;
            into_raw(file)
        }
        Err(e) => {
            *status = match &e {
                FileError::NotASaveState => 1,
                FileError::Unreadable(_) => 2,
            };
            unsafe { Bytes::report(error, e) };
            std::ptr::null_mut()
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_file_free(file: *mut SaveStateFile) {
    drop(unsafe { from_raw(file) });
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_file_created(file: &SaveStateFile) -> f64 {
    match SystemTime::from(file.created).duration_since(UNIX_EPOCH) {
        Ok(after) => after.as_secs_f64(),
        Err(before) => -before.duration().as_secs_f64(),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_file_configuration(file: &SaveStateFile) -> Bytes {
    Bytes::plist(&WireConfiguration::from(&file.configuration))
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_file_snapshot(file: &SaveStateFile) -> *mut Snapshot {
    into_raw(file.snapshot.clone())
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_file_make_machine(
    file: &SaveStateFile,
    now: Date,
    status: &mut i32,
    version: &mut i64,
) -> *mut Electron {
    match file.make_machine(&now.into()) {
        Ok(machine) => {
            *status = 0;
            into_raw(machine)
        }
        Err(e) => {
            *status = restore_error(Err(e), version);
            std::ptr::null_mut()
        }
    }
}

/// The file's data, compressed or not; or an error.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_file_data(file: &SaveStateFile, compressed: bool, error: *mut Bytes) -> Bytes {
    match if compressed { file.data() } else { file.portable_data() } {
        Ok(data) => data.into(),
        Err(e) => {
            unsafe { Bytes::report(error, e) };
            Bytes::NONE
        }
    }
}

// MARK: Rewinding

#[unsafe(no_mangle)]
pub extern "C" fn elk_rewind_enable(m: &mut Electron, seconds: f64, interval: f64) {
    m.enable_rewind(seconds, interval);
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_rewind_is_enabled(m: &Electron) -> bool {
    m.rewinder().is_some()
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_rewind_thumbnail_width() -> i32 {
    Rewinder::THUMBNAIL_WIDTH as i32
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_rewind_thumbnail_height() -> i32 {
    Rewinder::THUMBNAIL_HEIGHT as i32
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_rewind_point_count(m: &Electron) -> usize {
    m.rewinder().map_or(0, |r| r.points().len())
}

/// Copies the points' cycles, oldest first.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_rewind_cycles(m: &Electron, cycles: *mut u64, count: usize) {
    let points = m.rewinder().map_or(&[][..], |r| r.points());
    for (to, point) in unsafe { slice_mut(cycles, count) }.iter_mut().zip(points) {
        *to = point.cycle;
    }
}

/// Copies the picture at the point at `cycle` to a buffer with room for a thumbnail, and says how many pixels there were (none
/// if there's no picture, or no longer such a point).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_rewind_thumbnail(m: &Electron, cycle: u64, pixels: *mut u32) -> usize {
    let points = m.rewinder().map_or(&[][..], |r| r.points());
    let Some(point) = points.iter().rfind(|point| point.cycle == cycle) else { return 0 };
    unsafe { slice_mut(pixels, point.thumbnail.len()) }.copy_from_slice(&point.thumbnail);
    point.thumbnail.len()
}

/// Goes to a cycle: 0, or if that's too early, 1 (`earliest` is as early as it can go) or 2 (there's no history yet).
#[unsafe(no_mangle)]
pub extern "C" fn elk_rewind_seek(m: &mut Electron, cycle: u64, earliest: &mut u64) -> i32 {
    match m.seek(cycle) {
        Ok(()) => 0,
        Err(e) => {
            *earliest = e.earliest.unwrap_or(0);
            if e.earliest.is_some() { 1 } else { 2 }
        }
    }
}
