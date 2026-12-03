# MacElk

An Acorn Electron emulator for the Mac, built the way MacBeeb is, and from
much of MacBeeb's code: the 6502, the disc and tape formats, the TV, the
app around them.

## Building

    scripts/make-app.sh        # .build/app/MacElk.app (ad-hoc signed)
    swift run MacElk           # or run it straight from the package
    swift run elk --type 'PRINT 6*7\n' --seconds 2 --text   # headless

Tests boot the emulator, so run them optimised:

    swift test -c release

## What's emulated

- **The Electron:** a cycle-exact 6502 on the ULA's bus, with RAM slowed
  to 1MHz and held up by the screen in Modes 0 to 3, as the ULA does it
  (after David Banks's VHDL in ElectronFpga). Every screen mode, the
  cassette (UEF and CSW; Machine ▸ Fast Tape Loading runs flat out while
  the motor's on), sound, and
  the keyboard, typed into or pasted.
- **Memory upgrades:** Slogger and Elektuur Turbo boards, and Slogger's
  Master RAM Board in Turbo or 64K (shadow) mode with its OS 3.00.
- **Plus 1:** two cartridge slots, the analogue joystick port (game
  controllers are its joysticks) and the Centronics printer port, which
  prints into the Print Centre.
- **Plus 3:** the 1770 and 3½-inch drives with ADFS, and ACP's 1770 DFS
  for BBC Micro DFS discs. The drives can be heard (MAME's recordings). Opening a disc fits a Plus 3 and boots it.
- **Cartridges:** ROM cartridges (8K, 16K, 32K or two halves), Complex
  Software Systems' Sound Expansion, ACP's Advanced Battery-backed RAM
  (kept between runs) and Advanced Quarter Meg RAM, and Acorn's Tube
  interface with a 6502 Second Processor. Disc interfaces in a cartridge,
  each with two 5¼-inch drives: P.R.E.S. Advanced Plus 3/4, Slogger
  Pegasus 400 and Solidisk EFS. The Mega Games Cartridge, Slogger's
  Stop Press 64, and Slogger's Click (its clock, its RAM kept between
  runs, and its button: Machine ▸ Press Click Button, ⌥⌘K); and
  RAMTOP Retro's ElkSD-Plus 1, an SD card for MMFS (the card's image file
  is read and written in place).
- **First Byte interfaces:** a digital joystick at &FCC0, and a printer
  port at &FC71 (for First Byte's printer driver), which prints into the
  Print Centre.
- **ROMBox:** sideways ROM images and RAM, in pages 0 to 7 and 12 to 15.

The peripherals follow MAME's Electron devices (Nigel Barnes).

## Using it

- MacElk opens with a welcome screen: switch on an Electron, open a tape,
  disc or save state, or choose its hardware. Window ▸ Welcome to MacElk
  (⇧⌘1) brings it back; Settings ▸ General can open straight into an
  Electron instead.
- Drop a disc, tape or save state on the window, or use the File menu.
  A tape is loaded with CHAIN"" (after *TAPE if there's a Plus 3).
- **File ▸ Record Tape** records what's SAVEd to the cassette; stopping
  saves it as a UEF file.
- **Machine > Hardware…** (⌥⌘E) chooses what's plugged in. Changes power
  cycle the machine; discs and the tape stay in.
- **Rewind:** ⌥⌘← goes back 5 seconds; ⇧⌥⌘← shows the timeline.
- **Save states** (⇧⌘S, ⇧⌘L) keep everything, expansions included.
- **Debugger** (⌥⌘D): disassembly, memory, registers, breakpoints and
  watchpoints (with conditions and hit counts), stepping (F6, F7, F8),
  the hardware's state and an instruction trace.
- **Keyboard:** by default, keys type what they say on the Mac (Settings
  ▸ Keyboard has a physical layout too). Option is FUNC, F1 to F10 are
  FUNC with 1 to 0, Tab and End are COPY, and F12 is BREAK.

## ROMs

`Sources/ElkROMs/ROMs` has the OS, BASIC and the expansions' ROMs (see its
README for where each came from). Some MAME peripherals need ROMs that
aren't included, which you supply in the Hardware window: the Tube
interface's host ROM (elk-tube-1.21.rom), the disc interfaces' DFS ROMs,
the Mega Games Cartridge's, Stop Press 64's and Click's images, the
ElkSD's MMFS and its SD card image, and the ROMs for a
ROMBox.

## Credits

- MacBeeb, which much of this is: GPLv3.
- MAME's Electron drivers and devices (Nigel Barnes and others):
  BSD-3-Clause.
- The Tube and the Second Processor, from MacBeeb, after b2 (Tom Seddon):
  GPLv3.
- Elkulator and Clock Signal, for reference.
- ElectronFpga's ElectronULA.vhd (David Banks), for the ULA's timing.

The Electron's ROMs are copyright Acorn Computers and their successors;
the expansions' ROMs, their makers'.

MacElk is GPLv3 (see LICENSE).
