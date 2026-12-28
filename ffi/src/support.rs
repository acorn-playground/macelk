//! Bytes and property lists across the C API.

use std::slice;

use serde::Serialize;
use serde::de::DeserializeOwned;

/// Bytes (or UTF-8 text, or a binary property list) that the caller now owns, and gives back to `elk_bytes_free`. `data` is
/// null if there's nothing, which isn't the same as no bytes.
#[repr(C)]
pub struct Bytes {
    data: *mut u8,
    length: usize,
}

impl Bytes {
    pub const NONE: Bytes = Bytes { data: std::ptr::null_mut(), length: 0 };

    /// A value as a binary property list, as Swift's PropertyListDecoder reads it.
    pub fn plist(value: &impl Serialize) -> Bytes {
        let mut data = Vec::new();
        match plist::to_writer_binary(&mut data, value) {
            Ok(()) => data.into(),
            Err(_) => Bytes::NONE,
        }
    }

    /// Puts an error where the caller asked for it, if anywhere.
    ///
    /// # Safety
    /// `error` is null, or somewhere to write to.
    pub unsafe fn report(error: *mut Bytes, text: impl ToString) {
        if !error.is_null() {
            unsafe { error.write(text.to_string().into()) };
        }
    }
}

impl From<Vec<u8>> for Bytes {
    fn from(bytes: Vec<u8>) -> Self {
        let length = bytes.len();
        Bytes { data: Box::into_raw(bytes.into_boxed_slice()).cast(), length }
    }
}

impl From<String> for Bytes {
    fn from(text: String) -> Self {
        text.into_bytes().into()
    }
}

impl<T: Into<Bytes>> From<Option<T>> for Bytes {
    fn from(value: Option<T>) -> Self {
        value.map_or(Bytes::NONE, Into::into)
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_bytes_free(bytes: Bytes) {
    if !bytes.data.is_null() {
        drop(unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(bytes.data, bytes.length)) });
    }
}

/// The caller's `length` items at `data` (which may be null if there are none).
///
/// # Safety
/// They're there, and stay unchanged for as long as the slice is used.
pub unsafe fn slice<'a, T>(data: *const T, length: usize) -> &'a [T] {
    if data.is_null() || length == 0 { &[] } else { unsafe { slice::from_raw_parts(data, length) } }
}

/// The caller's buffer.
///
/// # Safety
/// As `slice`, and nothing else is using it.
pub unsafe fn slice_mut<'a, T>(data: *mut T, length: usize) -> &'a mut [T] {
    if data.is_null() || length == 0 { &mut [] } else { unsafe { slice::from_raw_parts_mut(data, length) } }
}

/// The caller's UTF-8 text.
///
/// # Safety
/// As `slice`.
pub unsafe fn text(data: *const u8, length: usize) -> String {
    String::from_utf8_lossy(unsafe { slice(data, length) }).into_owned()
}

/// A binary property list, as Swift's PropertyListEncoder writes it.
///
/// # Safety
/// As `slice`.
pub unsafe fn from_plist<T: DeserializeOwned>(data: *const u8, length: usize) -> Result<T, plist::Error> {
    plist::from_bytes(unsafe { slice(data, length) })
}

pub fn into_raw<T>(value: T) -> *mut T {
    Box::into_raw(Box::new(value))
}

pub fn option_into_raw<T>(value: Option<T>) -> *mut T {
    value.map_or(std::ptr::null_mut(), into_raw)
}

/// Takes back what `into_raw` gave out.
///
/// # Safety
/// `pointer` is null, or came from `into_raw` and won't be used again.
pub unsafe fn from_raw<T>(pointer: *mut T) -> Option<T> {
    (!pointer.is_null()).then(|| *unsafe { Box::from_raw(pointer) })
}
