use super::*;
use crate::test_support::resource;

#[test]
fn generated_state_machine_is_up_to_date() {
    assert!(
        include_str!("m6502_generated.rs") == m6502_gen::generate_rust(),
        "m6502_generated.rs is stale: run `cargo run -p m6502-gen`"
    );
}

/// A 6502 connected to 64K of flat RAM.
struct FlatMachine {
    cpu: M6502,
    memory: Vec<u8>,
    cycles: u64,
}

impl FlatMachine {
    fn new(variant: Variant) -> Self {
        FlatMachine { cpu: M6502::new(variant), memory: vec![0; 0x10000], cycles: 0 }
    }

    fn load(&mut self, bytes: &[u8], address: usize) {
        self.memory[address..address + bytes.len()].copy_from_slice(bytes);
    }

    /// Performs the CPU's pending bus access.
    #[inline(always)]
    fn access(&mut self) {
        let address = self.cpu.abus as usize;
        if self.cpu.access == BusAccess::Write {
            self.memory[address] = self.cpu.dbus;
        } else {
            self.cpu.dbus = self.memory[address];
        }
    }

    /// Runs one cycle: tick, then the bus access.
    #[inline(always)]
    fn step(&mut self) {
        self.cpu.tick();
        self.access();
        self.cycles += 1;
    }
}

// Klaus Dormann's 6502/65C02 functional and decimal tests (https://github.com/Klaus2m5/6502_65C02_functional_tests), as
// built by b2: success writes 0 to $FF00; failure is an instruction that jumps to itself.

fn functional_test(file: &str, load_address: usize, start_address: u16, variant: Variant) {
    let mut machine = FlatMachine::new(variant);
    machine.load(&resource(&format!("dormann/{file}")), load_address);
    machine.cpu.start_at(start_address);
    machine.access();

    let mut last_pc = None;
    let max_cycles = 200_000_000;
    while machine.cycles < max_cycles {
        machine.step();
        let cpu = &machine.cpu;
        if cpu.access == BusAccess::Write && cpu.abus == 0xFF00 {
            assert_eq!(cpu.dbus, 0, "test reported failure");
            return;
        }
        if cpu.is_about_to_execute() {
            assert!(
                last_pc != Some(cpu.abus),
                "trapped at ${:04X} after {} cycles: A={:02X} X={:02X} Y={:02X} P={:02X}",
                cpu.abus,
                machine.cycles,
                cpu.a,
                cpu.x,
                cpu.y,
                cpu.p()
            );
            last_pc = Some(cpu.abus);
        }
    }
    panic!("didn't finish in {max_cycles} cycles");
}

#[test]
fn dormann_6502_on_nmos() {
    functional_test("6502.bin", 0, 0x400, Variant::Nmos);
}
#[test]
fn dormann_6502_on_cmos() {
    functional_test("6502.bin", 0, 0x400, Variant::Cmos);
}
#[test]
fn dormann_6502_on_rockwell() {
    functional_test("6502.bin", 0, 0x400, Variant::Rockwell);
}
#[test]
fn dormann_65c02_on_cmos() {
    functional_test("65c02.bin", 0, 0x400, Variant::Cmos);
}
#[test]
fn dormann_65c02_rockwell_on_rockwell() {
    functional_test("65c02_rockwell.bin", 0, 0x400, Variant::Rockwell);
}
#[test]
fn dormann_decimal_on_nmos() {
    functional_test("d0.bin", 0x200, 0x200, Variant::Nmos);
}
#[test]
fn dormann_decimal_on_cmos() {
    functional_test("d1.bin", 0x200, 0x200, Variant::Cmos);
}
#[test]
fn dormann_decimal_on_rockwell() {
    functional_test("d1.bin", 0x200, 0x200, Variant::Rockwell);
}

/// Wolfgang Lorenz's C64 6502 test suite 2.15 (public domain), in the ASCII build from b2. The tests chain together by
/// "loading" the next one via the C64 KERNAL; the KERNAL entry points are trapped here.
#[test]
fn lorenz_suite() {
    let mut machine = FlatMachine::new(Variant::Nmos);
    let mut output = String::new();
    let mut failures: Vec<String> = Vec::new();
    let mut tests_run: Vec<String> = Vec::new();

    fn load(machine: &mut FlatMachine, name: &str) {
        let file = resource(&format!("lorenz/{name}"));
        machine.memory.fill(0);
        machine.load(&file[2..], u16::from_le_bytes([file[0], file[1]]) as usize);

        // Enough of the C64 for the tests.
        machine.memory[0x0002] = 0x00;
        machine.memory[0xA002] = 0x00;
        machine.memory[0xA003] = 0x80;
        machine.memory[0xFFFE] = 0x48;
        machine.memory[0xFFFF] = 0xFF;
        machine.memory[0x01FE] = 0xFF;
        machine.memory[0x01FF] = 0x7F;
        // IRQ handler: dispatches BRK via $0316, IRQ via $0314.
        #[rustfmt::skip]
        machine.load(&[0x48, 0x8A, 0x48, 0x98, 0x48, 0xBA, 0xBD, 0x04, 0x01,
                       0x29, 0x10, 0xF0, 0x03, 0x6C, 0x16, 0x03, 0x6C, 0x14, 0x03], 0xFF48);
        // Trapped KERNAL routines return straight away.
        machine.memory[0xFFD2] = 0x60; // print character
        machine.memory[0xE16F] = 0x60; // load
        machine.memory[0xFFE4] = 0x60; // scan keyboard

        machine.cpu.s = 0xFD;
        machine.cpu.i = true;
        machine.cpu.start_at(0x0816);
        machine.access();
    }

    load(&mut machine, "start");
    tests_run.push("start".into());

    let max_cycles = 50_000_000_000;
    while machine.cycles < max_cycles {
        machine.step();
        if !machine.cpu.is_about_to_execute() {
            continue;
        }
        match machine.cpu.abus {
            0xFFD2 => {
                machine.memory[0x030C] = 0;
                output.push(if machine.cpu.a == 13 { '\n' } else { machine.cpu.a as char });
            }
            0xE16F => {
                let address = u16::from_le_bytes([machine.memory[0xBB], machine.memory[0xBC]]) as usize;
                let length = machine.memory[0xB7] as usize;
                let name = String::from_utf8_lossy(&machine.memory[address..address + length]).into_owned();
                if name == "trap1" {
                    // The end of the tests that don't need C64 hardware.
                    assert!(failures.is_empty(), "failed: {}\n{output}", failures.join(", "));
                    assert!(tests_run.len() > 200);
                    println!("Lorenz: {} tests, {} cycles", tests_run.len(), machine.cycles);
                    return;
                }
                load(&mut machine, &name);
                tests_run.push(name);
            }
            0xFFE4 => {
                // Only called to wait for a key after reporting an error.
                failures.push(tests_run.last().unwrap().clone());
                machine.cpu.a = 3;
            }
            0x8000 | 0xA474 => panic!("{}: crashed into BASIC\n{output}", tests_run.last().unwrap()),
            _ => {}
        }
    }
    panic!("didn't finish in {max_cycles} cycles; last test {}", tests_run.last().unwrap());
}

/// CMOS ADC/SBC results for every input, recorded by Tom Seddon on a real Master 128 65C12 (from b2's etc/cmos_adc_sbc).
#[test]
fn cmos_decimal_matches_hardware() {
    for (name, op) in [("ADC", Op::AdcCmos), ("SBC", Op::SbcCmos)] {
        for (carry, decimal) in [(false, false), (false, true), (true, false), (true, true)] {
            let suffix = format!("{name}C{}D{}", carry as u8, decimal as u8);
            let expected_a = resource(&format!("cmos_adc_sbc/A{suffix}"));
            let expected_p = resource(&format!("cmos_adc_sbc/P{suffix}"));
            let mut cpu = M6502::new(Variant::Cmos);
            for operand in 0..=255u8 {
                for a in 0..=255u8 {
                    cpu.c = carry;
                    cpu.d = decimal;
                    cpu.a = a;
                    cpu.data = operand;
                    cpu.execute(op);
                    let index = a as usize + operand as usize * 256;
                    let p = expected_p[index];
                    let got = (cpu.a, cpu.c, cpu.z, cpu.v, cpu.n);
                    let want = (expected_a[index], p & 0x01 != 0, p & 0x02 != 0, p & 0x40 != 0, p & 0x80 != 0);
                    assert_eq!(got, want, "{suffix} A={a:02X} operand={operand:02X}");
                }
            }
        }
    }
}

fn disassemble(bytes: &[u8], variant: Variant) -> String {
    let (text, length) = M6502Disassembler::new(variant)
        .disassemble(0x1000, |a| bytes.get(a.wrapping_sub(0x1000) as usize).copied().unwrap_or(0));
    assert_eq!(length, bytes.len());
    text
}

#[test]
fn addressing_modes() {
    let nmos = |bytes: &[u8]| disassemble(bytes, Variant::Nmos);
    assert_eq!(nmos(&[0xEA]), "NOP");
    assert_eq!(nmos(&[0x0A]), "ASL A");
    assert_eq!(nmos(&[0xA9, 0x7F]), "LDA #$7F");
    assert_eq!(nmos(&[0xA5, 0x12]), "LDA $12");
    assert_eq!(nmos(&[0xB5, 0x12]), "LDA $12,X");
    assert_eq!(nmos(&[0xB6, 0x12]), "LDX $12,Y");
    assert_eq!(nmos(&[0xA1, 0x12]), "LDA ($12,X)");
    assert_eq!(nmos(&[0xB1, 0x12]), "LDA ($12),Y");
    assert_eq!(nmos(&[0xAD, 0x34, 0x12]), "LDA $1234");
    assert_eq!(nmos(&[0xBD, 0x34, 0x12]), "LDA $1234,X");
    assert_eq!(nmos(&[0xB9, 0x34, 0x12]), "LDA $1234,Y");
    assert_eq!(nmos(&[0x6C, 0xFC, 0xFF]), "JMP ($FFFC)");
    assert_eq!(nmos(&[0xD0, 0xFE]), "BNE $1000");
    assert_eq!(nmos(&[0x10, 0x10]), "BPL $1012");
}

#[test]
fn disassembler_variants() {
    assert_eq!(disassemble(&[0xB2, 0x80], Variant::Cmos), "LDA ($80)");
    assert_eq!(disassemble(&[0x7C, 0x00, 0x30], Variant::Cmos), "JMP ($3000,X)");
    assert_eq!(disassemble(&[0x89, 0x01], Variant::Cmos), "BIT #$01");
    assert_eq!(disassemble(&[0x1A], Variant::Cmos), "INC A");
    assert_eq!(disassemble(&[0x0F, 0x70, 0xFD], Variant::Rockwell), "BBR0 $70,$1000");
    assert_eq!(disassemble(&[0x87, 0x10], Variant::Rockwell), "SMB0 $10");
    assert_eq!(disassemble(&[0xA7, 0x10], Variant::Nmos), "LAX $10");
    assert_eq!(disassemble(&[0x02], Variant::Nmos), "HLT");
}
