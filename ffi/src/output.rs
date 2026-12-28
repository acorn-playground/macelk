//! The TV, sound and the tape recorder: shared by a machine and its host.

use std::sync::{Arc, Mutex, MutexGuard};

use elk_core::audio::{DiscDriveSounds, SampleRing};
use elk_core::machine::Electron;
use elk_core::tape::TapeRecorder;
use elk_core::video::TVOutput;

use crate::support::{Bytes, slice, slice_mut};

type Tv = Mutex<TVOutput>;
type Recorder = Mutex<TapeRecorder>;

fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(|e| e.into_inner())
}

/// Another reference to something shared, from the host's own (which it keeps).
///
/// # Safety
/// `pointer` is null, or came from `Arc::into_raw` and hasn't been freed.
unsafe fn share<T>(pointer: *const T) -> Option<Arc<T>> {
    if pointer.is_null() {
        return None;
    }
    unsafe {
        Arc::increment_strong_count(pointer);
        Some(Arc::from_raw(pointer))
    }
}

/// Lets go of the host's reference.
///
/// # Safety
/// As `share`; and it won't be used again.
unsafe fn release<T>(pointer: *const T) {
    if !pointer.is_null() {
        drop(unsafe { Arc::from_raw(pointer) });
    }
}

// MARK: The TV

#[unsafe(no_mangle)]
pub extern "C" fn elk_tv_new() -> *const Tv {
    Arc::into_raw(Arc::new(Mutex::new(TVOutput::default())))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_tv_free(tv: *const Tv) {
    unsafe { release(tv) };
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_tv_width() -> i32 {
    TVOutput::WIDTH as i32
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_tv_height() -> i32 {
    TVOutput::HEIGHT as i32
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_tv_frame_count(tv: &Tv) -> u64 {
    lock(tv).frame_count()
}

/// Copies the last whole frame's pixels, or the one being drawn, to a buffer with room for a frame.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_tv_copy_frame(tv: &Tv, current: bool, pixels: *mut u32) {
    let tv = lock(tv);
    let frame = if current { tv.current_frame() } else { tv.last_frame() };
    unsafe { slice_mut(pixels, frame.len()) }.copy_from_slice(frame);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_machine_set_tv(m: &mut Electron, tv: *const Tv) {
    m.tv = unsafe { share(tv) };
}

// MARK: Sound

#[unsafe(no_mangle)]
pub extern "C" fn elk_ring_new(capacity: usize) -> *const SampleRing {
    Arc::into_raw(Arc::new(SampleRing::new(capacity)))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_ring_free(ring: *const SampleRing) {
    unsafe { release(ring) };
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_ring_count(ring: &SampleRing) -> usize {
    ring.count()
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_ring_write(ring: &SampleRing, sample: f32) {
    ring.write(sample);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_ring_read(ring: &SampleRing, samples: *mut f32, count: usize) -> usize {
    ring.read(unsafe { slice_mut(samples, count) })
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_ring_discard_all(ring: &SampleRing) {
    ring.discard_all();
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_machine_attach_audio(m: &mut Electron, sample_rate: i32, ring: *const SampleRing) {
    if let Some(ring) = unsafe { share(ring) } {
        m.attach_audio(sample_rate, ring);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_machine_detach_audio(m: &mut Electron) {
    m.detach_audio();
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_machine_set_recording_audio(m: &mut Electron, ring: *const SampleRing) {
    m.recording_audio = unsafe { share(ring) };
}

/// A drive's sounds: `samples` has each sound's, one after another, and `counts` how many each has. Null if there aren't the
/// right number, or one's empty.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_sounds_new(
    rate: f64,
    samples: *const f32,
    counts: *const usize,
    sounds: usize,
) -> *const DiscDriveSounds {
    let counts = unsafe { slice(counts, sounds) };
    let mut samples = unsafe { slice(samples, counts.iter().sum()) };
    let mut each = Vec::new();
    for &count in counts {
        let (sound, rest) = samples.split_at(count);
        each.push(sound.to_vec());
        samples = rest;
    }
    let sounds = each.try_into().ok().and_then(|each| DiscDriveSounds::new(rate, each));
    sounds.map_or(std::ptr::null(), |sounds| Arc::into_raw(Arc::new(sounds)))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_sounds_free(sounds: *const DiscDriveSounds) {
    unsafe { release(sounds) };
}

/// A WAV file's rate, and its samples as 32-bit floats (mono); nothing if it isn't one.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_sounds_decode_wav(bytes: *const u8, length: usize, rate: &mut f64) -> Bytes {
    match DiscDriveSounds::decode_wav(unsafe { slice(bytes, length) }) {
        Some((r, samples)) => {
            *rate = r;
            samples.iter().flat_map(|sample| sample.to_ne_bytes()).collect::<Vec<u8>>().into()
        }
        None => Bytes::NONE,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_machine_set_drive_sounds(m: &mut Electron, sounds: *const DiscDriveSounds) {
    m.set_disc_drive_sounds(unsafe { share(sounds) });
}

// MARK: The tape recorder

#[unsafe(no_mangle)]
pub extern "C" fn elk_recorder_new() -> *const Recorder {
    Arc::into_raw(Arc::new(Mutex::new(TapeRecorder::default())))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_recorder_free(recorder: *const Recorder) {
    unsafe { release(recorder) };
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_recorder_byte_count(recorder: &Recorder) -> usize {
    lock(recorder).byte_count()
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_recorder_uef(recorder: &Recorder) -> Bytes {
    lock(recorder).uef().into()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_machine_set_tape_recorder(m: &mut Electron, recorder: *const Recorder) {
    m.set_tape_recorder(unsafe { share(recorder) });
}
