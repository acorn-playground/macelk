use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

/// A single-producer, single-consumer ring of audio samples. The emulation thread writes; the audio render callback
/// reads. Lock-free, so safe to read from a real-time thread.
pub struct SampleRing {
    /// Samples' bits.
    storage: Box<[AtomicU32]>,
    /// Total samples written and read, ever. Only the producer stores `written`, only the consumer stores `read`.
    written: AtomicUsize,
    read: AtomicUsize,
}

impl SampleRing {
    pub fn new(capacity: usize) -> Self {
        SampleRing {
            storage: (0..capacity).map(|_| AtomicU32::new(0)).collect(),
            written: AtomicUsize::new(0),
            read: AtomicUsize::new(0),
        }
    }

    pub fn capacity(&self) -> usize {
        self.storage.len()
    }

    /// Samples waiting to be read.
    pub fn count(&self) -> usize {
        // (The read count first: between the two, the other side can only add to what's here.)
        let read = self.read.load(Ordering::Acquire);
        self.written.load(Ordering::Acquire) - read
    }

    fn sample(&self, index: usize) -> f32 {
        f32::from_bits(self.storage[index % self.storage.len()].load(Ordering::Relaxed))
    }

    /// Producer: appends a sample, dropping it if the ring is full.
    #[inline]
    pub fn write(&self, sample: f32) {
        let w = self.written.load(Ordering::Relaxed);
        if w - self.read.load(Ordering::Acquire) >= self.storage.len() {
            return;
        }
        self.storage[w % self.storage.len()].store(sample.to_bits(), Ordering::Relaxed);
        self.written.store(w + 1, Ordering::Release);
    }

    /// Consumer: fills `buffer`, padding with the last sample (to avoid a click) if there aren't enough. Returns how many
    /// were real.
    pub fn read(&self, buffer: &mut [f32]) -> usize {
        let r = self.read.load(Ordering::Relaxed);
        let available = self.written.load(Ordering::Acquire) - r;
        let n = available.min(buffer.len());
        for (i, sample) in buffer[..n].iter_mut().enumerate() {
            *sample = self.sample(r + i);
        }
        let last = match (n, r) {
            (0, 0) => 0.0,
            (0, _) => self.sample(r - 1),
            _ => buffer[n - 1],
        };
        buffer[n..].fill(last);
        self.read.store(r + n, Ordering::Release);
        n
    }

    /// Consumer: drops everything waiting (sound from before it was heard).
    pub fn discard_all(&self) {
        self.read.store(self.written.load(Ordering::Acquire), Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_order_drops_when_full_and_pads() {
        let ring = SampleRing::new(4);
        let mut out = [9.0; 3];
        assert_eq!(ring.read(&mut out), 0);
        assert_eq!(out, [0.0; 3]);
        (1..=6).for_each(|i| ring.write(i as f32));
        assert_eq!(ring.count(), 4);
        assert_eq!(ring.read(&mut out), 3);
        assert_eq!(out, [1.0, 2.0, 3.0]);
        assert_eq!(ring.read(&mut out), 1);
        assert_eq!(out, [4.0; 3]);
        assert_eq!(ring.read(&mut out), 0);
        assert_eq!(out, [4.0; 3]);
        ring.write(7.0);
        ring.discard_all();
        assert_eq!(ring.count(), 0);
    }
}
