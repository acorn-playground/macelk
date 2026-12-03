# ROM images

These are copyright Acorn Computers and their successors (and, for the
expansions, their makers), not GPL. They're included, as MacBeeb includes
the BBC Micro's, so the emulator works out of the box.

All come from the Elkulator 1.0 release
(elkulator.acornelectron.co.uk/ElkulatorV1.0Linux.tar.gz, its `roms`
folder), as Elkulator's own Readme-ROMS.txt directs. "MAME" says whether
the SHA-1 matches the image MAME's Electron drivers expect.

| File | ROM | SHA-1 | MAME |
| --- | --- | --- | --- |
| os100.rom | Electron OS 1.00 | 2863b45dc880a7ed91ad9828795a3eb5ed0bcdd4 | **No**: MAME has only the 32K OS+BASIC (os_basic.ic2), and BASIC plus this doesn't match it. To check against a known good dump. |
| basic2.rom | BBC BASIC 2 (as the BBC Micro's) | 4a7393f3a45ea309f744441c16723e2ef447a281 | Yes (basic.rom) |
| plus1-100.rom | Plus 1 Expansion 1.00 (4K) | 2de04ab7c81414d6c9c967f965c53fc276392463 | Yes (plus1.rom) |
| adfs100.rom | Plus 3 Acorn ADFS 1.00 | e7c7a1094d50a3579751df2007269067c8ff6812 | Yes (adfs.rom) |
| acp-dfs220.rom | ACP 1770 DFS 2.20, for the Plus 3 | eaf340b64a0a747ec479e575cc7b07cf928fd845 | No entry (MAME has 2.00 and 2.10) |
| mrb-os300.rom | Slogger Master RAM Board OS 3.00 | e759e77efd8073c74a04b3907adcca4c6edd1cc8 | **No** (MAME's os_300.rom is 165e42ff…): to check |
| css-sound-expansion-300.rom | Complex Software Systems Sound Expansion 3.0 | 2e409b92c97cda34ff25c2951e5f799125fe7e32 | No entry |
| tube110.rom | 6502 Second Processor Tube OS 1.10 (from MacBeeb, which has it from b2) | 5f461811edd22c08d5fb0e13a7bae99ee571c9f6 | n/a (a BBC Micro ROM) |
