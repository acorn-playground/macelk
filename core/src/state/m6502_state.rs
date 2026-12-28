use serde::{Deserialize, Serialize};

use crate::cpu::{BusAccess, M6502, Op, State};

/// Everything that changes as the CPU runs, for save states.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct M6502Snapshot {
    abus: u16,
    dbus: u8,
    access: u8,
    a: u8,
    x: u8,
    y: u8,
    s: u8,
    pc: u16,
    flags: u8,
    ad: u16,
    ia: u16,
    data: u8,
    opcode: u8,
    op: u8,
    acarry: bool,
    d1x1: bool,
    state: u16,
    nmi_vector: bool,
    nmi_recheck: bool,
    irq_flags: u8,
    nmi_flags: u8,
    #[serde(rename = "deviceIRQFlags")]
    device_irq_flags: u8,
    #[serde(rename = "deviceNMIFlags")]
    device_nmi_flags: u8,
    #[serde(rename = "opcodePC")]
    opcode_pc: u16,
}

impl M6502Snapshot {
    /// Whether every value is one the CPU could have had. (Check before restoring a snapshot from a file.)
    pub fn is_valid(&self) -> bool {
        self.access <= BusAccess::Interrupt as u8 && self.op < Op::COUNT && self.state < State::COUNT
    }
}

impl BusAccess {
    fn from_raw(raw: u8) -> BusAccess {
        use BusAccess::*;
        [Write, Data, Instruction, Address, Dummy, Opcode, Interrupt][raw as usize]
    }
}

impl Op {
    fn from_raw(raw: u8) -> Op {
        assert!(raw < Op::COUNT);
        // SAFETY: Op is repr(u8), with a case for every value below COUNT.
        unsafe { std::mem::transmute(raw) }
    }
}

impl State {
    fn from_raw(raw: u16) -> State {
        assert!(raw < State::COUNT);
        // SAFETY: State is repr(u16), with a case for every value below COUNT.
        unsafe { std::mem::transmute(raw) }
    }
}

impl M6502 {
    pub fn snapshot(&self) -> M6502Snapshot {
        M6502Snapshot {
            abus: self.abus,
            dbus: self.dbus,
            access: self.access as u8,
            a: self.a,
            x: self.x,
            y: self.y,
            s: self.s,
            pc: self.pc,
            flags: self.c as u8
                | (self.z as u8) << 1
                | (self.i as u8) << 2
                | (self.d as u8) << 3
                | (self.v as u8) << 6
                | (self.n as u8) << 7,
            ad: self.ad,
            ia: self.ia,
            data: self.data,
            opcode: self.opcode,
            op: self.op as u8,
            acarry: self.acarry,
            d1x1: self.d1x1,
            state: self.state as u16,
            nmi_vector: self.nmi_vector,
            nmi_recheck: self.nmi_recheck,
            irq_flags: self.irq_flags,
            nmi_flags: self.nmi_flags,
            device_irq_flags: self.device_irq_flags,
            device_nmi_flags: self.device_nmi_flags,
            opcode_pc: self.opcode_pc,
        }
    }

    /// (Panics unless the snapshot `is_valid`.)
    pub fn restore(&mut self, s: &M6502Snapshot) {
        self.abus = s.abus;
        self.dbus = s.dbus;
        self.access = BusAccess::from_raw(s.access);
        self.a = s.a;
        self.x = s.x;
        self.y = s.y;
        self.s = s.s;
        self.pc = s.pc;
        self.set_p(s.flags);
        self.ad = s.ad;
        self.ia = s.ia;
        self.data = s.data;
        self.opcode = s.opcode;
        self.op = Op::from_raw(s.op);
        self.acarry = s.acarry;
        self.d1x1 = s.d1x1;
        self.state = State::from_raw(s.state);
        self.nmi_vector = s.nmi_vector;
        self.nmi_recheck = s.nmi_recheck;
        self.irq_flags = s.irq_flags;
        self.nmi_flags = s.nmi_flags;
        self.device_irq_flags = s.device_irq_flags;
        self.device_nmi_flags = s.device_nmi_flags;
        self.opcode_pc = s.opcode_pc;
    }
}
