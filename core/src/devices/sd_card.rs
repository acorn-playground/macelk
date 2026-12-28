//! An SD card in SPI mode, a byte at a time, as MMFS drives one: SDHC (block addressed), with the commands MMFS and its kin
//! use. After the SD Association's Physical Layer Simplified Specification.
//!
//! What's on the card is kept by an `SDCardStorage` (a file, as the app has it): not in save states (cards are big), so
//! rewinding doesn't undo writes.

use serde::{Deserialize, Serialize};

pub const BLOCK_SIZE: usize = 512;
pub type Block = [u8; BLOCK_SIZE];

/// Where an SD card's blocks are kept.
pub trait SDCardStorage: Send {
    /// 512-byte blocks.
    fn block_count(&self) -> usize;
    fn read_block(&mut self, index: usize) -> Block;
    fn write_block(&mut self, index: usize, block: &Block);
}

/// An SD card's blocks in memory.
pub struct MemorySDCardStorage {
    bytes: Vec<u8>,
}

impl MemorySDCardStorage {
    pub fn new(mut bytes: Vec<u8>) -> Self {
        bytes.resize(bytes.len().next_multiple_of(BLOCK_SIZE), 0);
        MemorySDCardStorage { bytes }
    }
}

impl SDCardStorage for MemorySDCardStorage {
    fn block_count(&self) -> usize {
        self.bytes.len() / BLOCK_SIZE
    }

    fn read_block(&mut self, index: usize) -> Block {
        self.bytes.as_chunks().0.get(index).copied().unwrap_or([0; BLOCK_SIZE])
    }

    fn write_block(&mut self, index: usize, block: &Block) {
        if let Some(bytes) = self.bytes.as_chunks_mut().0.get_mut(index) {
            *bytes = *block;
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Receiving {
    None,
    /// CMD24: waiting for the data token, then 512 bytes and the CRC.
    Block {
        index: usize,
        multiple: bool,
    },
}

pub struct SDCard {
    pub storage: Option<Box<dyn SDCardStorage>>,

    /// Not yet through ACMD41.
    idle: bool,
    /// The last command was CMD55: this one's an application command.
    app_command: bool,
    command: Vec<u8>,
    /// Bytes queued to send.
    output: Vec<u8>,
    output_index: usize,

    receiving: Receiving,
    received: Vec<u8>,
    waiting_for_token: bool,
    /// CMD18: the next block to send once the queued one's gone.
    reading_from: Option<usize>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SDCardState {
    pub idle: bool,
}

impl SDCard {
    pub fn new(storage: Option<Box<dyn SDCardStorage>>) -> Self {
        SDCard {
            storage,
            idle: true,
            app_command: false,
            command: Vec::new(),
            output: Vec::new(),
            output_index: 0,
            receiving: Receiving::None,
            received: Vec::new(),
            waiting_for_token: false,
            reading_from: None,
        }
    }

    /// Chip select released: what's half done is forgotten.
    pub fn deselect(&mut self) {
        self.command.clear();
    }

    /// One byte each way.
    pub fn exchange(&mut self, input: u8) -> u8 {
        let reply = self.next_output();
        if let Receiving::Block { index, multiple } = self.receiving {
            self.receive(input, index, multiple);
        } else if !self.command.is_empty() || input & 0xC0 == 0x40 {
            self.command.push(input);
            if let Ok(command) = <[u8; 6]>::try_from(&self.command[..]) {
                self.command.clear();
                self.perform(command);
            }
        }
        reply
    }

    fn next_output(&mut self) -> u8 {
        let Some(&byte) = self.output.get(self.output_index) else { return 0xFF };
        self.output_index += 1;
        if self.output_index == self.output.len()
            && let Some(next) = self.reading_from
        {
            // Multiple block read: the next block follows.
            self.queue_block(next, &[0xFF]);
            self.reading_from = Some(next + 1);
        }
        byte
    }

    fn send(&mut self, parts: &[&[u8]]) {
        self.output = parts.concat();
        self.output_index = 0;
    }

    /// One byte's wait (Ncr), then the response.
    fn reply(&mut self, bytes: &[u8]) {
        self.send(&[&[0xFF], bytes]);
    }

    fn r1(&self) -> u8 {
        self.idle as u8
    }

    fn block_count(&self) -> usize {
        self.storage.as_ref().map_or(0, |storage| storage.block_count())
    }

    fn queue_block(&mut self, index: usize, prefix: &[u8]) {
        let data = self.storage.as_mut().map_or([0; BLOCK_SIZE], |storage| storage.read_block(index));
        self.send(&[prefix, &[0xFF, 0xFE], &data, &[0xFF, 0xFF]]);
    }

    fn perform(&mut self, bytes: [u8; 6]) {
        let index = bytes[0] & 0x3F;
        let argument = u32::from_be_bytes([bytes[1], bytes[2], bytes[3], bytes[4]]) as usize;
        let app = std::mem::take(&mut self.app_command);
        let r1 = self.r1();
        if self.storage.is_none() && index != 0 {
            self.reply(&[0x04 | r1]);
            return;
        }
        match (app, index) {
            (_, 0) => {
                // GO_IDLE_STATE.
                self.idle = true;
                self.reading_from = None;
                self.receiving = Receiving::None;
                self.reply(&[0x01]);
            }
            // SEND_IF_COND: 2.7-3.6V, the check pattern echoed.
            (_, 8) => self.reply(&[r1, 0x00, 0x00, (argument >> 8 & 0x0F) as u8, argument as u8]),
            (_, 55) => {
                self.app_command = true;
                self.reply(&[r1]);
            }
            // SEND_OP_COND: as an application command, or MMC's: the same.
            (true, 41) | (false, 1) => {
                self.idle = false;
                self.reply(&[0x00]);
            }
            // READ_OCR: powered up, high capacity, 3.2-3.4V.
            (_, 58) => self.reply(&[r1, 0xC0, 0xFF, 0x80, 0x00]),
            // SET_BLOCKLEN: only 512 makes sense for SDHC; accepted.
            (_, 16) => self.reply(&[r1]),
            (_, 9) => self.queue_register(self.csd()),
            (_, 10) => self
                .queue_register([0x4D, 0x45, 0x4D, 0x61, 0x63, 0x45, 0x6C, 0x6B, 0x10, 0, 0, 0, 1, 0x01, 0x6A, 0x01]),
            (_, 13) => self.reply(&[r1, 0x00]),
            (_, 12) => {
                // STOP_TRANSMISSION: a stuff byte, then R1 and a moment busy.
                self.reading_from = None;
                self.send(&[&[0xFF, 0xFF, r1, 0x00, 0xFF]]);
            }
            (_, 17 | 18 | 24 | 25) if argument >= self.block_count() => self.reply(&[0x40 | r1]),
            (_, 17) => self.queue_block(argument, &[0xFF, r1]),
            (_, 18) => {
                self.queue_block(argument, &[0xFF, r1]);
                self.reading_from = Some(argument + 1);
            }
            (_, 24 | 25) => {
                self.receiving = Receiving::Block { index: argument, multiple: index == 25 };
                self.waiting_for_token = true;
                self.received.clear();
                self.reply(&[r1]);
            }
            // Erase counts and such: accepted, nothing to say.
            (true, 23 | 22 | 51) => self.reply(&[r1]),
            // CRC_ON_OFF: CRCs aren't checked anyway.
            (_, 59) => self.reply(&[r1]),
            _ => self.reply(&[0x04 | r1]),
        }
    }

    fn receive(&mut self, input: u8, index: usize, multiple: bool) {
        if self.waiting_for_token {
            match input {
                0xFE if !multiple => self.waiting_for_token = false,
                0xFC if multiple => self.waiting_for_token = false,
                0xFD if multiple => {
                    // Stop: a moment busy.
                    self.receiving = Receiving::None;
                    self.send(&[&[0xFF, 0x00, 0xFF]]);
                }
                _ => {}
            }
            self.received.clear();
            return;
        }
        self.received.push(input);
        // 512 bytes and two of CRC.
        if self.received.len() < BLOCK_SIZE + 2 {
            return;
        }
        if let (Some(storage), Some(block)) = (&mut self.storage, self.received.first_chunk()) {
            storage.write_block(index, block);
        }
        // Data accepted, then busy for a moment.
        self.send(&[&[0x05, 0x00, 0x00, 0xFF]]);
        self.receiving = if multiple { Receiving::Block { index: index + 1, multiple } } else { Receiving::None };
        self.waiting_for_token = multiple;
    }

    fn queue_register(&mut self, bytes: [u8; 16]) {
        let r1 = self.r1();
        self.send(&[&[0xFF, r1, 0xFF, 0xFE], &bytes, &[0xFF, 0xFF]]);
    }

    /// CSD version 2 (SDHC): the size as C_SIZE, in 512K units.
    fn csd(&self) -> [u8; 16] {
        let size = (self.block_count() / 1024).max(1) - 1;
        let (high, middle, low) = ((size >> 16 & 0x3F) as u8, (size >> 8) as u8, size as u8);
        [0x40, 0x0E, 0x00, 0x32, 0x5B, 0x59, 0x00, high, middle, low, 0x7F, 0x80, 0x0A, 0x40, 0x00, 0x01]
    }

    pub fn state(&self) -> SDCardState {
        SDCardState { idle: self.idle }
    }

    pub fn restore(&mut self, state: &SDCardState) {
        self.idle = state.idle;
        self.command.clear();
        self.output.clear();
        self.output_index = 0;
        self.receiving = Receiving::None;
        self.reading_from = None;
        self.app_command = false;
    }
}
