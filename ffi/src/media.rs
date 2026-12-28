//! Discs and tapes. A disc or tape in a machine is the machine's: `elk_machine_disc` and `elk_machine_tape` lend it, until the
//! machine's next used.

use elk_core::discs::blank_disc::BlankDisc;
use elk_core::discs::disc::{Disc, DiscError, ImageFormat};
use elk_core::discs::disc_volume::{DiscVolume, Location, ReadError};
use elk_core::machine::Electron;
use elk_core::tape::Tape;
use elk_core::tape::csw::{self, CSWError};
use elk_core::tape::tape::TapeState;
use elk_core::tape::uef::{self, UEFError};

use crate::support::{Bytes, from_raw, into_raw, option_into_raw, slice, text};

/// Image formats by number, in the order Swift has them.
const FORMATS: [ImageFormat; 6] =
    [ImageFormat::Ssd, ImageFormat::Dsd, ImageFormat::Adf, ImageFormat::Adl, ImageFormat::Img, ImageFormat::Dos];

fn format_number(format: ImageFormat) -> i32 {
    FORMATS.iter().position(|f| *f == format).map_or(-1, |i| i as i32)
}

fn at<T: Copy>(all: &[T], number: i32) -> Option<T> {
    usize::try_from(number).ok().and_then(|i| all.get(i)).copied()
}

// MARK: Discs

/// The image format a file name's extension says, or -1.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_disc_format(path: *const u8, length: usize) -> i32 {
    ImageFormat::from_path(&unsafe { text(path, length) }).map_or(-1, format_number)
}

/// 0, or why not: 1 too large, 2 the wrong size, 3 it holds sectors the format can't (`shortfalls` says which, a line each).
unsafe fn disc_error(error: DiscError, shortfalls: *mut Bytes) -> i32 {
    match error {
        DiscError::TooLarge => 1,
        DiscError::BadSize => 2,
        DiscError::NotDFSImage(lines) => {
            unsafe { Bytes::report(shortfalls, lines.join("\n")) };
            3
        }
    }
}

/// A disc from an image file; null, with an error (as `elk_disc_image`'s), if it isn't one.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_disc_from_image(
    bytes: *const u8,
    length: usize,
    format: i32,
    status: &mut i32,
    shortfalls: *mut Bytes,
) -> *mut Disc {
    let bytes = unsafe { slice(bytes, length) };
    let disc = at(&FORMATS, format).ok_or(DiscError::BadSize).and_then(|format| Disc::from_image(bytes, format));
    match disc {
        Ok(disc) => {
            *status = 0;
            into_raw(disc)
        }
        Err(error) => {
            *status = unsafe { disc_error(error, shortfalls) };
            std::ptr::null_mut()
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_disc_free(disc: *mut Disc) {
    drop(unsafe { from_raw(disc) });
}

/// A copy (sharing the tracks until either's written).
#[unsafe(no_mangle)]
pub extern "C" fn elk_disc_clone(disc: &Disc) -> *mut Disc {
    into_raw(Disc::from_state(&disc.state()))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_disc_image(disc: &Disc, format: i32, status: &mut i32, shortfalls: *mut Bytes) -> Bytes {
    match at(&FORMATS, format).ok_or(DiscError::BadSize).and_then(|format| disc.to_image(format)) {
        Ok(image) => {
            *status = 0;
            image.into()
        }
        Err(error) => {
            *status = unsafe { disc_error(error, shortfalls) };
            Bytes::NONE
        }
    }
}

/// Whether it's been written to since this was last asked.
#[unsafe(no_mangle)]
pub extern "C" fn elk_disc_take_written(disc: &mut Disc) -> bool {
    disc.take_written()
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_machine_drive_count(m: &Electron) -> i32 {
    m.drives().len() as i32
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_machine_disc(m: &mut Electron, drive: i32) -> *mut Disc {
    let disc = usize::try_from(drive).ok().and_then(|drive| m.drive_mut(drive)?.disc_mut());
    disc.map_or(std::ptr::null_mut(), |disc| disc)
}

/// Puts a disc in a drive (or takes it out, if it's null) and gives back the one that was there, if any. If there's no such
/// drive, that's the disc.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_machine_insert_disc(m: &mut Electron, disc: *mut Disc, drive: i32) -> *mut Disc {
    let disc = unsafe { from_raw(disc) };
    let old = match usize::try_from(drive) {
        Ok(drive) => m.insert_disc(disc, drive).unwrap_or_else(|disc| disc),
        Err(_) => disc,
    };
    option_into_raw(old)
}

// MARK: Blank discs

/// The kinds in Swift's order: their image's format.
#[unsafe(no_mangle)]
pub extern "C" fn elk_blank_format(kind: i32) -> i32 {
    at(&BlankDisc::ALL, kind).map_or(-1, |kind| format_number(kind.format()))
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_blank_is_adfs(kind: i32) -> bool {
    at(&BlankDisc::ALL, kind).is_some_and(BlankDisc::is_adfs)
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_blank_max_title_length(kind: i32) -> i32 {
    at(&BlankDisc::ALL, kind).map_or(0, |kind| kind.max_title_length() as i32)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_blank_image(kind: i32, title: *const u8, length: usize) -> Bytes {
    at(&BlankDisc::ALL, kind).map(|kind| kind.image(&unsafe { text(title, length) })).into()
}

// MARK: What's on a disc

/// A disc's files; null, with `status` 1 if it isn't DFS or ADFS and 2 if it's protected.
#[unsafe(no_mangle)]
pub extern "C" fn elk_volume_new(disc: &Disc, status: &mut i32) -> *mut DiscVolume {
    match DiscVolume::new(disc) {
        Ok(volume) => {
            *status = 0;
            into_raw(volume)
        }
        Err(error) => {
            *status = match error {
                ReadError::Unrecognised => 1,
                ReadError::Protected => 2,
            };
            std::ptr::null_mut()
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_volume_free(volume: *mut DiscVolume) {
    drop(unsafe { from_raw(volume) });
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_volume_is_adfs(volume: &DiscVolume) -> bool {
    volume.is_adfs()
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_volume_side_count(volume: &DiscVolume) -> i32 {
    volume.side_count() as i32
}

/// Whether there's such a side to ask about.
fn side(volume: &DiscVolume, side: i32) -> Option<usize> {
    usize::try_from(side).ok().filter(|side| volume.is_adfs() || *side < volume.side_count())
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_volume_title(volume: &DiscVolume, on: i32) -> Bytes {
    side(volume, on).map(|side| volume.title(side)).into()
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_volume_boot_option(volume: &DiscVolume, on: i32) -> i32 {
    side(volume, on).map_or(0, |side| volume.boot_option(side) as i32)
}

fn location(volume: &DiscVolume, on: i32, directory: i64) -> Option<Location> {
    Some(Location { side: side(volume, on)?, directory: usize::try_from(directory).ok()? })
}

/// The files at a place (`Item`s), or an error's text.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_volume_items(volume: &DiscVolume, side: i32, directory: i64, error: *mut Bytes) -> Bytes {
    let Some(location) = location(volume, side, directory) else {
        unsafe { Bytes::report(error, "there's no such side") };
        return Bytes::NONE;
    };
    match volume.items(location) {
        Ok(items) => Bytes::plist(&items),
        Err(e) => {
            unsafe { Bytes::report(error, e) };
            Bytes::NONE
        }
    }
}

/// The contents of the `index`th of `elk_volume_items`.
#[unsafe(no_mangle)]
pub extern "C" fn elk_volume_contents(volume: &DiscVolume, side: i32, directory: i64, index: usize) -> Bytes {
    let Some(location) = location(volume, side, directory) else { return Bytes::NONE };
    let items = volume.items(location).unwrap_or_default();
    items.get(index).map(|item| volume.contents(item, location)).into()
}

// MARK: Tapes

/// A tape from a UEF; null, with `status` 1 if it isn't one, 2 if its compression's bad and 3 if it's cut short (in `chunk`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_tape_from_uef(
    bytes: *const u8,
    length: usize,
    status: &mut i32,
    chunk: &mut u16,
) -> *mut Tape {
    match uef::tape(unsafe { slice(bytes, length) }) {
        Ok(tape) => {
            *status = 0;
            into_raw(tape)
        }
        Err(error) => {
            *status = match error {
                UEFError::NotUEF => 1,
                UEFError::BadGzip => 2,
                UEFError::Truncated(id) => {
                    *chunk = id;
                    3
                }
            };
            std::ptr::null_mut()
        }
    }
}

/// A tape from a CSW; null, with `status` 1 if it isn't one, 2 if it's a kind that isn't supported and 3 if it's damaged.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_tape_from_csw(bytes: *const u8, length: usize, status: &mut i32) -> *mut Tape {
    match csw::tape(unsafe { slice(bytes, length) }) {
        Ok(tape) => {
            *status = 0;
            into_raw(tape)
        }
        Err(error) => {
            *status = match error {
                CSWError::NotCSW => 1,
                CSWError::Unsupported => 2,
                CSWError::BadData => 3,
            };
            std::ptr::null_mut()
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_tape_free(tape: *mut Tape) {
    drop(unsafe { from_raw(tape) });
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_tape_state(tape: &Tape) -> *mut TapeState {
    into_raw(tape.state())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_tape_state_free(state: *mut TapeState) {
    drop(unsafe { from_raw(state) });
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_tape_from_state(state: &TapeState) -> *mut Tape {
    into_raw(Tape::from_state(state))
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_tape_duration(tape: &Tape) -> f64 {
    tape.duration()
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_tape_elapsed(tape: &Tape) -> f64 {
    tape.elapsed()
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_tape_is_at_end(tape: &Tape) -> bool {
    tape.is_at_end()
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_machine_tape(m: &Electron) -> *const Tape {
    m.tape().map_or(std::ptr::null(), |tape| tape)
}

/// Puts a tape in the recorder (or takes it out, if it's null) and gives back the one that was there, if any.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_machine_insert_tape(m: &mut Electron, tape: *mut Tape) -> *mut Tape {
    option_into_raw(m.insert_tape(unsafe { from_raw(tape) }))
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_machine_rewind_tape(m: &mut Electron) {
    m.rewind_tape();
}
