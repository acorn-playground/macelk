#!/usr/bin/env python3
"""Takes the novella question out of Exile's Electron tape.

    scripts/patch-exile-novella.py ORIGINAL.uef PATCHED.uef

Exile asks for a word from its novella once the game has loaded ("Please type
this word from the novella: Page 37, 6th line from bottom, 2nd word from
right"). The patched tape skips the question as if the right word had been
typed: the game starts straight after loading.

How: the game file ("Game2", loaded at &1000) is decrypted twice when it's run.
Layer 1 XORs it with a keystream that doesn't depend on the data, so a change
to a tape byte changes only the same byte of its output. Layer 2 (at &787D,
run with the 6502's decimal flag set) feeds each plaintext byte into the key
for the next. The question is asked by &72D4: JSR &73ED picks a question and
puts the question's two table values in &08 and &09; the rest asks, reads and
checks the word (its first hash against &08), and on success &73AD puts &09
and the word's second hash in &1AA5 and &1AA6. Those two bytes end up at
&0BA5 and &0BA6 when the game moves itself down; nothing in the game was seen
to read them (a watchpoint through start-up and several minutes of play, and
no instruction addresses them), and the right word's second hash isn't &09 or
any simple function of it, so they're set to &09 both. The patch replaces the
code after JSR &73ED with

    72D7  LDA &09
    72D9  STA &1AA5
    72DC  STA &1AA6
    72DF  JMP &7469      ; clears the screen and returns

and sets the next two bytes (the question loop, now never reached) so that
layer 2's key and carry are back to what they were. So only 13 bytes of the
tape change, plus the CRCs of the blocks they're in.

The layer 2 state and inputs below were recorded in MacElk as the original
tape loaded.
"""

import gzip
import hashlib
import struct
import sys

ORIGINAL_SHA256 = "5f1b1312851a8f437d5c85aabecdf4796f63e54a580b4bda1c83c04f84094db5"
GAME_FILE = b"Game2"
GAME_LOAD = 0x1000

# Layer 2 at &72D7: the key and carry it decrypts that byte with, and its
# inputs (layer 1's output) for &72D7 to &72E3.
START = 0x72D7
START_KEY, START_CARRY = 0x68, 1
INPUTS = bytes.fromhex("48E973242A31C878DC087AD0EF")
ORIGINAL = bytes.fromhex("206E74A2EBA971209B71A215A9")
# The state it reaches at &72E4, which the patch must reach too.
END_KEY, END_CARRY = 0x67, 1

PATCH = bytes.fromhex("A5098DA51A8DA61A4C6974")


def adc_decimal(a, b, carry):
    """The NMOS 6502's ADC in decimal mode: the sum and the carry."""
    low = (a & 0x0F) + (b & 0x0F) + carry
    if low >= 0x0A:
        low = ((low + 6) & 0x0F) + 0x10
    total = (a & 0xF0) + (b & 0xF0) + low
    if total >= 0xA0:
        total += 0x60
    return total & 0xFF, 1 if total >= 0x100 else 0


def next_key(plain, key, carry):
    """Layer 2's key and carry for the next byte (the loop at &7875)."""
    a, carry = adc_decimal(plain ^ key ^ 0xF2, key, carry)
    return adc_decimal(a, 0x97, carry)


def layer2_inputs(plaintext):
    """The layer 2 inputs that decrypt to `plaintext` from &72D7, and the end state."""
    key, carry = START_KEY, START_CARRY
    out = bytearray()
    for plain in plaintext:
        out.append(plain ^ key)
        key, carry = next_key(plain, key, carry)
    return bytes(out), (key, carry)


def patched_plaintext():
    """The patch, then two bytes that bring layer 2 back to its original state."""
    for first in range(256):
        for second in range(256):
            plain = PATCH + bytes([first, second])
            if layer2_inputs(plain)[1] == (END_KEY, END_CARRY):
                return plain
    raise SystemExit("no two bytes resynchronise layer 2")


def crc(data):
    """The CRC of an Acorn tape block (stored high byte first)."""
    value = 0
    for byte in data:
        value ^= byte << 8
        for _ in range(8):
            value = ((value << 1) ^ 0x1021) & 0xFFFF if value & 0x8000 else (value << 1) & 0xFFFF
    return value


def game_blocks(uef):
    """(data offset, length, block number) of the game file's blocks in the UEF."""
    blocks = []
    i = 12
    while i < len(uef):
        chunk, length = struct.unpack_from("<HI", uef, i)
        body = i + 6
        if chunk == 0x0100 and uef[body] == 0x2A:
            end = uef.index(0, body + 1)
            name = uef[body + 1:end]
            header = end + 1
            number, size = struct.unpack_from("<HH", uef, header + 8)
            data = header + 19
            assert crc(uef[body + 1:header + 17]) == struct.unpack_from(">H", uef, header + 17)[0]
            assert crc(uef[data:data + size]) == struct.unpack_from(">H", uef, data + size)[0]
            if name.startswith(GAME_FILE):
                blocks.append((data, size, number))
        i = body + length
    return blocks


def main():
    if len(sys.argv) != 3:
        raise SystemExit(__doc__.split("\n\n")[1])
    original = open(sys.argv[1], "rb").read()
    if hashlib.sha256(original).hexdigest() != ORIGINAL_SHA256:
        raise SystemExit("that isn't the Exile tape this patch is for (Exile_E.uef)")
    uef = bytearray(gzip.decompress(original))
    assert uef[:10] == b"UEF File!\x00"

    old_inputs, _ = layer2_inputs(ORIGINAL)
    assert old_inputs == INPUTS, "the recorded layer 2 state doesn't decrypt the original"
    plain = patched_plaintext()
    new_inputs, _ = layer2_inputs(plain)

    blocks = sorted(game_blocks(uef), key=lambda b: b[2])
    assert [b[2] for b in blocks] == list(range(len(blocks))), "the game file's blocks aren't all there"
    changed = set()
    for n, (old, new) in enumerate(zip(INPUTS, new_inputs)):
        offset = START + n - GAME_LOAD
        for data, size, number in blocks:
            start = number * 256
            if start <= offset < start + size:
                uef[data + offset - start] ^= old ^ new
                changed.add((data, size))
                break
        else:
            raise SystemExit(f"&{START + n:04X} isn't in the game file")
    for data, size in changed:
        struct.pack_into(">H", uef, data + size, crc(uef[data:data + size]))

    with open(sys.argv[2], "wb") as out:
        out.write(gzip.compress(bytes(uef), mtime=0))
    print(f"patched &{START:04X}-&{START + len(plain) - 1:04X} as {plain.hex(' ').upper()}; "
          f"{len(changed)} block(s) changed")


if __name__ == "__main__":
    main()
