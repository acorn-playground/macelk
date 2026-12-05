# Tape provenance

Each game on the Game Library's shelf plays from its tape image, `Tapes/<game id>.uef`, as
`Data/top20.json`'s `tapeFile` names it. The tapes are the publishers' and authors' work,
not MacElk's, and aren't covered by its licence.

The tape images were supplied by the project owner on 5 December 2026, and copied here
under the catalogue's names (the originals' names are below), unchanged except Exile's. All
are gzipped UEF files.

Exile's tape has its novella question taken out: the game starts straight after loading,
without asking for a word from the novella that came with it (the novella is widely
available online). `scripts/patch-exile-novella.py` makes it from the original (whose
SHA-256 is in the table) and says how; 13 bytes of one block of the game file change, and
that block's CRC.

A game whose tape file is missing from the bundle is still on the shelf, cover and all,
marked "Tape not included" and not playable. Putting the file back in `Tapes/` under the
name the catalogue gives (and rebuilding) makes it playable again; nothing else needs to
change.

## How they load

MacElk plays each game on an Electron as it came (no expansions), types `CHAIN ""` and
runs at full speed while the cassette motor is on. `TopTwentyTapeTests` (in
Tests/ElkCoreTests; `MACELK_GAME_TESTS=1 swift test -c release --filter TopTwentyTapeTests`)
loads every bundled tape that way and checks the game is running: the motor has stopped,
the CPU isn't in BASIC or the OS's tape filing system, and the screen doesn't show the
filing system's Searching or Loading messages. A few games show a title and wait for a key
before loading the rest (Palace of Magic, Citadel, Repton, Repton 3); the
test presses it, and the catalogue's `tip` tells players. Boffin 2's first
program is machine code, so the catalogue loads it with `*RUN`.

| Rank | Game | Tape | Supplied as | Bytes | SHA-256 | Notes |
|---:|---|---|---|---:|---|---|
| 1 | Elite | elite.uef | `Elite-SRR_E.uef` | 24515 | `a2058f944beeb8684bf3724c0e34cb796b0b48e1e35660207765e4f2b412f519` |  |
| 2 | Citadel | citadel.uef | `Citadel_E.hq.uef` | 24167 | `25055d08c83b88550493dfa59b76c1ce80eecbcb34d8ea9a8c932ae5d491ab78` |  |
| 3 | Snapper | snapper.uef | `Snapper_E.uef` | 7514 | `f4b119f01d37a37d34163a39180ebbaf5ac467aa88eaf988bd2af5c237212968` |  |
| 4 | Repton | repton.uef | `Repton_E.uef` | 24399 | `66b615c7c7c4487710e418c47b5628e790099d9fb8c86a2251358cd1d6702ab1` |  |
| 5 | Exile | exile.uef | `Exile_E.uef` | 50599 | `5f1b1312851a8f437d5c85aabecdf4796f63e54a580b4bda1c83c04f84094db5` | As supplied. The bundled tape (`5de0ab539995be48327ed7857236cae9d0b13cf6e98f725f5db5a8873bdfd42d`) is it without the novella question (see above). |
| 6 | Chuckie Egg | chuckie-egg.uef | `ChuckieEgg_E.uef` | 8182 | `72f80edd924b5aaa359c5c6e547ee9b53d51c694710a8d8d216600258871716c` |  |
| 7 | Arcadians | arcadians.uef | `Arcadians_E.uef` | 14491 | `ecb2d2004308fc31f2b66778314b33266ef0abf835f539f92dbf5096af39a215` |  |
| 8 | Palace of Magic | palace-of-magic.uef | `PalaceOfMagic_E.uef` | 24222 | `48c3f24c64a0bbed2e71d6eb7689f421146e6e3b36256026ea4eabeda0879b63` |  |
| 9 | Repton 3 | repton-3.uef | `Repton3_E.uef` | 40938 | `bdc03db4284125a2f924230364c439db07b319c3d45765b893fc74bdc59af307` |  |
| 10 | Dunjunz | dunjunz.uef | `Dunjunz_E.uef` | 29079 | `f9541995616d7016b01c5ca32c19abe01593f7d3b2a81f906767042748858c18` |  |
| 11 | Boffin 2 | boffin-2.uef | `Boffin2-modified_BE.uef` | 16537 | `b1dc200fbd229351a1b94696e617772e97ed87fdd24d7b1baffa4042981a5191` | A modified version of the tape (so supplied). |
| 12 | Starship Command | starship-command.uef | `StarshipCommand_E.uef` | 12960 | `b15f03ac91f588d9b29473c08c5648568b480847658cde3b4183a261b5b00abd` |  |
| 13 | Twin Kingdom Valley | twin-kingdom-valley.uef | `Twin Kingdom Valley.uef` | 21339 | `5693a463de0cb616009d4b36b7d4d5ae6ed1259ed98f64b289a471036e954b52` |  |
| 14 | Frak! | frak.uef | `FrakV11_E.uef` | 24221 | `0cbcddee90c37266913c5a6d3ecaf5df4ed489419dbddac60a2e26c21f4406a7` |  |
| 15 | Thrust | thrust.uef | `Thrust_E.uef` | 19184 | `91feb9f489f0d61bd3c36c9358bd5b36818d2b720e738c4d10fb12548fe5eae8` |  |
| 16 | Frenzy | frenzy.uef | `Frenzy_E.uef` | 8754 | `8d78886eb371b942eb4335ceae3b9b49441a423889d78b4acfac53fdd1637560` |  |
| 17 | Yie Ar Kung-Fu | yie-ar-kung-fu.uef | `YieArKungFu_E.uef` | 19064 | `2720a4b897c323d54c1ed0f4581d3ba74d4a4ebdba65868faf2d56a921b0bd2e` |  |
| 18 | Ghouls | ghouls.uef | `Ghouls-PIASRR_E.uef` | 17768 | `b62d4ad772c0dcdf6e1dec480f2052e07d5da1e227fd091c155d0a198b8da7b2` |  |
| 19 | Crazee Rider | crazee-rider.uef | `CrazeeRider_E.uef` | 26817 | `47ea49be7727c59ccc0f4d00e5ac319b1bc890ea6c1de8bedeb66aa7ab130b95` |  |
| 20 | Skirmish | skirmish.uef | `Skirmish_E.uef` | 10897 | `7265cd4fe5a20c6a7bb47c5eecd8b869752d9c37f45272e386db38ac74f205e9` |  |

## Credits

Authors and years in `Data/top20.json` are as Acorn Electron World
(https://www.acornelectron.co.uk/) gives them for each game's Electron
release: the first release date on its page, and its author line.
