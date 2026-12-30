# MacElk

An Acorn Electron emulator for the Mac, built the way MacBeeb is, and from
much of MacBeeb's code: the 6502, the disc and tape formats, the TV, the
app around them. The emulation is Rust; the app is Swift.

![MacElk playing Repton 3](screenshot.png)

## Building

You need Xcode and [Rust](https://rustup.rs) (for a universal build,
`rustup target add aarch64-apple-darwin x86_64-apple-darwin`).

    scripts/make-app.sh        # .build/app/MacElk.app (ad-hoc signed)
    scripts/build-core.sh      # or just the core, which the package links; then
    swift run MacElk           # run it straight from the package
    swift run elk --type 'PRINT 6*7\n' --seconds 2 --text   # headless

Run `scripts/build-core.sh` again after changing any Rust
(`PROFILE=quick` makes that take seconds).

The core has its own tests, and the Swift package's run on top of it:

    cargo test
    scripts/build-core.sh && swift test

Loading every game in the Game Library from its tape takes longer (about
a minute), so it only runs when asked:

    MACELK_GAME_TESTS=1 swift test -c release --filter TopTwentyTapeTests

## How it's put together

- `core/` is the emulator, in Rust: the 6502, the ULA, the expansions,
  discs, tapes, save states, rewinding and the debugger. It has no user
  interface, clock or threads. `gen/` writes the 6502's state machine
  (`core/src/cpu/m6502_generated.rs`): `cargo run -p m6502-gen`.
- `ffi/` is its C API (`ffi/include/elk.h`; `scripts/check-header.py`
  checks the two agree), and the WebAssembly module's exports.
- `Sources/ElkCore` is the C API as Swift: everything else in `Sources`
  (the app, `elk`, `macelk-mcp`) is written on that.

Save states go both ways between this and the versions of MacElk whose
core was Swift.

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

## In a browser

`web/` runs MacElk's Electron in a page, compiled to WebAssembly: see
[web/README.md](web/README.md). It's on the Acorn Playground site at
[acornplayground.org/play/macelk](https://acornplayground.org/play/macelk).

## Releases

`scripts/release.sh 1.0` builds a universal app signed with the Developer
ID, notarises and staples it and a DMG, and makes the Sparkle update zip
and `appcast.xml` (keeping earlier releases listed). `--publish` then tags
the commit and creates the GitHub release with all three. The app checks
`https://github.com/acorn-playground/macelk/releases/latest/download/appcast.xml`
(MacElk ▸ Check for Updates…, and in the background); builds without the
signing key, such as `scripts/make-app.sh`'s, don't check.

Before a release, add a `## 1.0` section to `WHATSNEW.md` (newest first:
an optional line of introduction, then `- ` bullets with inline Markdown);
the release script won't build without it. The section becomes the GitHub
release's notes and is embedded in the appcast, so Sparkle's update window
shows it. The app bundles the whole file: on the first launch after an
update it opens What's New, with the releases since the version last run
marked New, and Help ▸ What's New in MacElk opens it any time.

It reads `APPLE_ID`, `APPLE_APP_SPECIFIC_PASSWORD`, `APPLE_TEAM_ID` and
`CSC_NAME` from `.env.local` (ignored by git). The Sparkle EdDSA key is in
the login keychain under the account `macelk`; create it once with
`.build/artifacts/sparkle/Sparkle/bin/generate_keys --account macelk`, and
keep a backup (`-x FILE` exports it): losing it means existing installs
can't verify new updates.

## Game Library

Window ▸ Game Library (⇧⌘K), or Browse Games on the welcome screen, opens
a bookshelf of the **Electron Top 20**: the twenty Electron games voted
for by the retro community and counted down by
[The Lairds Lair](https://www.youtube.com/watch?v=Ql3-Axef0ck), from
Skirmish at 20 to Elite at 1. Each comes with its cover and its tape, so
it's ready to play: Play sets up an Electron as the game needs (a fresh
one, in the window in front, or a new window), puts the tape in and loads
it at full speed. A few games show a title and wait for a key before
loading the rest; their details say so.

- **My Games** is your own shelf: drop tapes (UEF, CSW), disc images
  (ADFS, DFS) and cover pictures on it, and say what hardware each game
  wants (a memory upgrade, a Plus 1, a Plus 3) and how it starts (CHAIN"",
  booting the disc, or a command to type). They're kept in Application
  Support/MacElk/My Games.
- **Quick saves:** while a game from the library is playing, File ▸ Quick
  Save (⇧⌘F6) saves it exactly as it is, tape and all, and Quick Load
  (⇧⌘F5) goes back. The last five are kept per game, and shown with their
  screenshots in the game's details.

The games are their publishers' and authors' work; see
`Sources/ElkLibrary/TAPES.md` and `COVERS.md` for where the tapes and
covers came from.

## Using it

- MacElk opens with a welcome screen: switch on an Electron, browse the
  Game Library, open a tape, disc or save state, or choose its hardware.
  Window ▸ Welcome to MacElk (⇧⌘1) brings it back; Settings ▸ General can
  open straight into an Electron or the Game Library instead.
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

## Headless and MCP

`elk` runs an Electron without a window and prints the screen or saves a
screenshot:

    swift run -c release elk --game repton --screenshot repton.png
    swift run -c release elk --tape game.uef --load --seconds 5 --text
    swift run -c release elk --list-games

`--game ID` plays one of the Game Library's top 20 (its tape, the
hardware it needs and its load command). `--tape FILE --load [COMMAND]`
loads any tape, with CHAIN"" unless you give a command such as `*RUN`.
Either way, it runs until the tape has loaded: the motor off for 20
seconds, nothing read from the tape for 10 (a title screen waiting for a
key), or the end of the tape. `elk` with no arguments lists the rest
(`--disc`, `--plus1`, `--plus3`, `--cartridge`, `--type`, ...).

`macelk-mcp` is an MCP server (stdio) that lets an agent drive an
Electron. `list_games` and `play_game` do the same for the top 20, and
`load_tape` loads any tape, stopping in the same way. After a game's
title screen, `press_keys` and `run` carry on.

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
- The Rust crates the core uses (plist, serde, lzfse_rust and what they
  need): see `Licences/Rust crates.txt`, which `scripts/licences.sh`
  writes.
- [Sparkle](https://sparkle-project.org), by Andy Matuschak, Kornel
  Lesiński, Mayur Pawashe, C.W. Betts and its contributors (MIT, with
  bsdiff by Colin Percival, sais-lite by Yuta Mori and ed25519 by Orson
  Peters): how MacElk updates itself.
- ElectronFpga's ElectronULA.vhd (David Banks), for the ULA's timing.
- The Game Library's top 20 was voted for by the retro community, for
  The Lairds Lair's countdown on YouTube. MacElk isn't affiliated with
  The Lairds Lair.

The Electron's ROMs are copyright Acorn Computers and their successors;
the expansions' ROMs, their makers'. The Game Library's games and their
covers are copyright their publishers and authors, and aren't covered by
MacElk's licence.

MacElk is GPLv3 (see LICENSE).

## Licensing

This project is publicly distributed under the GNU General Public License, version 3.

James Randall, as copyright holder, retains the right to distribute and license his original code under alternative terms, including incorporation into proprietary commercial products published under the Playable Things brand.

Third-party components remain subject to their respective licences. This statement does not alter the rights granted to recipients under the GNU General Public License.

Much of MacElk comes from MacBeeb, parts of which are ported from b2 and jsbeeb, and some follows MAME's source. That work remains its authors' copyright, under their licences: see Credits above and the file headers. The statement above covers only James Randall's original code.
