# What's New in MacElk

<!--
One section per release, newest first: "## VERSION" (optionally "— DATE"),
then a line of introduction if wanted, then "- " bullets. Inline Markdown
(**bold**, *italic*, `code`, [links](https://…)) is fine. The app shows the
sections since the version a user last ran; scripts/release.sh uses the
release's section for the GitHub release and Sparkle's update window, and
won't build a release without one.
-->

## 1.1.1

- **Opening files from Finder:** with MacBeeb or MacArch installed too, disc and tape images now offer every app that can open them in Finder's Open With, whichever you installed last. MacBeeb opens `.ssd`, `.dsd`, `.uef` and `.csw` files unless you choose otherwise, and MacArch ADFS discs. To have MacElk open them, select one in Finder, choose File ▸ Get Info, pick MacElk under Open With and click Change All…. Update all the apps you have for this to work fully.

## 1.1

- **Function keys:** F1 to F10 (with fn, on most Mac keyboards) are FUNC with 1 to 0, and now work in games and at the BASIC prompt.
- **Controls for each game:** keyboard mappings and gamepad settings can be set for one game, from Machine ▸ Controls for This Game… or the “For” menu in Settings, as well as for all games.
- **Exile** starts straight after loading, without asking for a word from its novella.

## 1.0.1

- **What's New** opens once after an update, not every time MacElk starts.
- **The welcome screen** has its full-window look back, without a title bar.

## 1.0

MacElk 1.0.

- **The welcome screen** shows the acorn the Electron prints after its name, as a real one does.
- **In a browser, too:** MacElk's Electron now runs in a web page, compiled to WebAssembly. Switch one on at [acornplayground.org](https://acornplayground.org/play/macelk).

## 0.9

The first release of MacElk, an Acorn Electron emulator for the Mac.

- **The Electron:** OS 1.00 and BBC BASIC 2, with the ULA's screen modes, sound and cassette, at the right speed (2MHz from ROM, slower from RAM the screen shares).
- **The Game Library:** the Electron Top 20, voted for by the retro community and counted down by The Lairds Lair, each with its cover and tape, ready to play. Add your own tapes and discs to My Games, and quick save any game from the library.
- **Expansions:** the Plus 1 (cartridges, joysticks, printer), the Plus 3 (ADFS discs, and ACP's DFS), disc interface cartridges, memory upgrades, sound expansions, the Click and ElkSD cartridges and more (Machine ▸ Hardware…).
- **Tapes:** load UEF and CSW tapes, at real speed or fast, and record what you SAVE to a new tape.
- **Save states and rewind:** save the whole machine at any moment, or go back a few seconds (⌥⌘←).
- **Debugger:** disassembly, memory, breakpoints and watchpoints, stepping and an instruction trace (⌥⌘D).
- **For AI agents:** an MCP server that drives an Electron, in the app or headless, and plays the Game Library's games.
- **Updates:** MacElk checks for new versions itself (MacElk ▸ Check for Updates…).
