//! Everything a debugger window shows, gathered on the emulation thread in one go and handed to the user interface as a
//! value. (After MacBeeb's.)

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize, Serializer};

use super::debugger::{Breakpoint, TraceEntry, kind, os_entry_name};
use super::electron_debug::HardwareSection;
use crate::cpu::{M6502Disassembler, Variant};
use crate::machine::Electron;
use crate::state::Data;

/// What a debugger front end wants to see.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DebugView {
    /// Where the disassembly starts; None follows the PC.
    pub disassembly_start: Option<u16>,
    pub disassembly_lines: usize,
    pub memory_address: u16,
    pub memory_length: usize,
    pub trace_count: usize,
}

impl Default for DebugView {
    fn default() -> Self {
        DebugView {
            disassembly_start: None,
            disassembly_lines: 64,
            memory_address: 0,
            memory_length: 512,
            trace_count: 200,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Line {
    pub address: u16,
    pub bytes: Data,
    pub text: String,
    /// The OS entry point a JSR or JMP goes to, if it's one.
    pub comment: Option<&'static str>,
    #[serde(rename = "isPC")]
    pub is_pc: bool,
    /// The execute breakpoints set here (enabled or not).
    pub breakpoints: Vec<i64>,
    pub breakpoint_enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Register {
    pub name: &'static str,
    pub value: i64,
    /// Hex digits to show.
    pub digits: u8,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Flag {
    pub name: &'static str,
    pub set: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TraceLine {
    pub index: usize,
    pub entry: TraceEntry,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StackEntry {
    pub address: u16,
    pub value: u8,
}

/// (The debugger's stop, which isn't here, is asked for separately.)
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DebugSnapshot {
    pub cycles: u64,
    pub pc: u16,
    pub at_instruction: bool,
    pub registers: Vec<Register>,
    pub flags: Vec<Flag>,
    pub rom_page: u8,
    pub rom_page_name: String,
    pub disassembly: Vec<Line>,
    pub memory: Data,
    /// The stack from S+1 up to &1FF (at most 48 bytes).
    pub stack: Vec<StackEntry>,
    pub breakpoints: Vec<Breakpoint>,
    pub hardware: Vec<HardwareSection>,
    pub tracing: bool,
    pub trace: Vec<TraceLine>,
}

impl Serialize for TraceEntry {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Fields {
            cycle: u64,
            pc: u16,
            a: u8,
            x: u8,
            y: u8,
            s: u8,
            p: u8,
            bytes: Data,
        }
        let &TraceEntry { cycle, pc, a, x, y, s, p, .. } = self;
        Fields { cycle, pc, a, x, y, s, p, bytes: self.bytes().into() }.serialize(serializer)
    }
}

impl DebugSnapshot {
    pub fn new(m: &mut Electron, view: &DebugView) -> Self {
        m.create_debugger();
        let m = &*m;
        let debugger = m.debugger().expect("it's just been created");
        let cpu = &m.cpu;
        let pc = m.instruction_address();
        let register = |name, value: i64, digits| Register { name, value, digits };
        let registers = vec![
            register("A", cpu.a as i64, 2),
            register("X", cpu.x as i64, 2),
            register("Y", cpu.y as i64, 2),
            register("S", cpu.s as i64, 2),
            register("P", cpu.p() as i64, 2),
            register("PC", pc as i64, 4),
        ];
        let flags = [("N", cpu.n), ("V", cpu.v), ("D", cpu.d), ("I", cpu.i), ("Z", cpu.z), ("C", cpu.c)];

        let read = |address: u16| m.peek(address);
        let disassembler = M6502Disassembler::new(Variant::Nmos);
        // Instructions known to have run are reliable places to start.
        let known: BTreeSet<u16> = if debugger.is_tracing() {
            debugger.trace().last(256).iter().map(|entry| entry.pc).collect()
        } else {
            [].into()
        };
        let start = view.disassembly_start.unwrap_or_else(|| start_before(pc, &known, &disassembler, &read));

        let mut disassembly = Vec::new();
        let mut address = start;
        for _ in 0..view.disassembly_lines {
            let (text, length) = disassembler.disassemble(address, read);
            let bytes: Vec<u8> = (0..length as u16).map(|i| read(address.wrapping_add(i))).collect();
            let comment = match bytes[..] {
                [0x20 | 0x4C, low, high] => os_entry_name(u16::from_le_bytes([low, high])),
                _ => None,
            };
            let here = debugger
                .breakpoints()
                .iter()
                .filter(|b| b.kind & kind::EXECUTE != 0 && b.start == b.end && b.start == address);
            disassembly.push(Line {
                address,
                bytes: bytes.into(),
                text,
                comment,
                is_pc: address == pc,
                breakpoints: here.clone().map(|b| b.id).collect(),
                breakpoint_enabled: here.clone().any(|b| b.enabled),
            });
            match address.checked_add(length as u16) {
                Some(next) => address = next,
                None => break,
            }
        }

        let trace = if debugger.is_tracing() { debugger.trace().last(view.trace_count) } else { Vec::new() };
        let trace = trace.into_iter().enumerate().map(|(index, entry)| {
            let read = |a: u16| entry.bytes().get(a.wrapping_sub(entry.pc) as usize).copied().unwrap_or(0);
            TraceLine { index, entry, text: disassembler.disassemble(entry.pc, read).0 }
        });

        DebugSnapshot {
            cycles: m.cycles,
            pc,
            at_instruction: m.is_at_instruction(),
            registers,
            flags: flags.into_iter().map(|(name, set)| Flag { name, set }).collect(),
            rom_page: m.ula.rom_page(),
            rom_page_name: m.rom_page_name(m.ula.rom_page()),
            disassembly,
            memory: (0..view.memory_length)
                .map(|i| m.peek(view.memory_address.wrapping_add(i as u16)))
                .collect::<Vec<u8>>()
                .into(),
            stack: m.stack_contents().into_iter().map(|(address, value)| StackEntry { address, value }).collect(),
            breakpoints: debugger.breakpoints().to_vec(),
            hardware: m.hardware_state(),
            tracing: debugger.is_tracing(),
            trace: trace.collect(),
        }
    }
}

/// A disassembly start a few instructions before `pc` that lands on it: preferably one in `known` (addresses instructions
/// ran from).
fn start_before(pc: u16, known: &BTreeSet<u16>, disassembler: &M6502Disassembler, read: &impl Fn(u16) -> u8) -> u16 {
    // How many instructions from `start` reach `pc` exactly, if any.
    let lands = |start: u16| {
        let mut address = start;
        let mut count = 0;
        while address != pc && count < 30 {
            let next = address.wrapping_add(disassembler.disassemble(address, read).1 as u16);
            // Stepped over the PC: this start is out of step.
            if next > pc && address < pc {
                return None;
            }
            address = next;
            count += 1;
        }
        (address == pc).then_some(count)
    };
    let starts = || (1..=24).rev().map(|back| pc.wrapping_sub(back));
    starts()
        .find(|start| known.contains(start) && lands(*start).is_some())
        .or_else(|| starts().find(|start| lands(*start).is_some_and(|count| count >= 4)))
        .unwrap_or(pc)
}
