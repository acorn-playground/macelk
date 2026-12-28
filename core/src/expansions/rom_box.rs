use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::expansion::ROMCartridge;
use crate::state::device_state::DeviceState;
use crate::state::swift::{Payload, pages};
use crate::state::{ByteArray, Data};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Socket {
    /// The page, 0-7 or 12-15.
    pub page: u8,
    /// The ROM's name, or "RAM".
    pub name: String,
    /// 16K: the ROM (an 8K one appears twice), or RAM's contents.
    pub image: ByteArray,
    pub writable: bool,
}

impl Socket {
    pub fn rom(page: u8, name: &str, image: &[u8]) -> Self {
        Socket { page, name: name.to_owned(), image: Self::rom_image(image).into(), writable: false }
    }

    /// 16K of sideways RAM.
    pub fn ram(page: u8) -> Self {
        Socket { page, name: "RAM".to_owned(), image: vec![0; 0x4000].into(), writable: true }
    }

    /// A ROM as a socket holds it.
    pub fn rom_image(image: &[u8]) -> Vec<u8> {
        let mut image = ROMCartridge::pad(image);
        image.truncate(0x4000);
        image
    }
}

/// Sideways ROM (and RAM) sockets on the expansion port: Slogger's ROMBox and its kind. Each socket is one paged ROM page
/// (0-7 or 12-15; the ULA keeps 8-11), holding a ROM image or 16K of RAM. As MAME's electron/rombox.cpp (Nigel Barnes,
/// BSD-3-Clause), which takes the page selected from writes to &FE05; here the machine passes it in.
pub struct ROMBox {
    pub(crate) sockets: Vec<SocketState>,
    /// By page: the socket's index.
    by_page: [Option<usize>; 16],
}

pub(crate) struct SocketState {
    pub page: u8,
    pub name: String,
    image: Vec<u8>,
    pub writable: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ROMBoxState {
    /// The RAM sockets' contents, by page.
    #[serde(with = "pages")]
    ram: BTreeMap<u8, Data>,
}

impl ROMBox {
    pub fn new(sockets: &[Socket]) -> Self {
        let mut by_page = [None; 16];
        for (index, socket) in sockets.iter().enumerate() {
            if socket.page < 16 && !(8..=11).contains(&socket.page) {
                by_page[socket.page as usize] = Some(index);
            }
        }
        let sockets = sockets.iter().map(|socket| {
            // (A configuration that's been edited could have any size.)
            let mut image = socket.image.to_vec();
            image.resize(0x4000, 0xFF);
            SocketState { page: socket.page, name: socket.name.clone(), image, writable: socket.writable }
        });
        ROMBox { sockets: sockets.collect(), by_page }
    }

    pub fn read(&self, address: u16, page: u8) -> Option<u8> {
        if !(0x8000..0xC000).contains(&address) {
            return None;
        }
        self.by_page[(page & 0x0F) as usize].map(|index| self.sockets[index].image[(address & 0x3FFF) as usize])
    }

    pub fn write(&mut self, address: u16, value: u8, page: u8) {
        if let Some(index) = self.by_page[(page & 0x0F) as usize]
            && (0x8000..0xC000).contains(&address)
            && self.sockets[index].writable
        {
            self.sockets[index].image[(address & 0x3FFF) as usize] = value;
        }
    }

    pub fn saved_state(&self) -> DeviceState {
        let ram = self.sockets.iter().filter(|s| s.writable).map(|s| (s.page, s.image.clone().into())).collect();
        DeviceState::ROMBox(Payload { value: ROMBoxState { ram } })
    }

    pub fn restore(&mut self, state: &DeviceState) {
        let DeviceState::ROMBox(Payload { value: s }) = state else { return };
        for socket in self.sockets.iter_mut().filter(|socket| socket.writable) {
            if let Some(data) = s.ram.get(&socket.page)
                && data.len() == 0x4000
            {
                socket.image.clone_from(data);
            }
        }
    }
}

/// First Byte's joystick interface: one Atari-style digital joystick, read at &FCC0 (bits 0-4: up, down, left, right, fire;
/// low when pressed). As MAME's electron/fbjoy.cpp (Nigel Barnes, BSD-3-Clause).
pub struct FirstByteJoystick {
    state: u8,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FirstByteJoystickState {
    state: u8,
}

impl Default for FirstByteJoystick {
    fn default() -> Self {
        FirstByteJoystick { state: 0xFF }
    }
}

impl FirstByteJoystick {
    #[inline(always)]
    pub fn read(&self, address: u16) -> Option<u8> {
        (address == 0xFCC0).then_some(self.state)
    }

    /// The stick's direction (past halfway; x and y from -1, left or down, to 1, right or up) and the fire button.
    pub fn set_joystick(&mut self, x: f64, y: f64, fire: bool) {
        let pressed = (y > 0.5) as u8
            | ((y < -0.5) as u8) << 1
            | ((x < -0.5) as u8) << 2
            | ((x > 0.5) as u8) << 3
            | (fire as u8) << 4;
        self.state = !pressed;
    }

    pub fn saved_state(&self) -> DeviceState {
        DeviceState::FirstByteJoystick(Payload { value: FirstByteJoystickState { state: self.state } })
    }

    pub fn restore(&mut self, state: &DeviceState) {
        let DeviceState::FirstByteJoystick(Payload { value: s }) = state else { return };
        self.state = s.state;
    }
}

/// First Byte's printer interface: a Centronics port on the expansion connector, where the Plus 1 has its (&FC71 data, &FC72
/// b7 busy). After MAME's electron/fbprint.cpp (Nigel Barnes, BSD-3-Clause). The printer's never busy. It needs a printer
/// driver: First Byte's, or the user's own.
#[derive(Default)]
pub struct FirstBytePrinter;

impl FirstBytePrinter {
    #[inline(always)]
    pub fn read(&self, address: u16) -> Option<u8> {
        (address == 0xFC72).then_some(0x7F)
    }
}
