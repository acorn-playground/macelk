// The WebAssembly module in Node, through the same wrapper the page uses:
// it boots with MacElk's ROMs, types, loads a tape and makes sound.
// Needs ../.build-wasm/elk.wasm (scripts/build-wasm.sh).

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { ElkModule, ROM, Status, TapeFormat } from "../src/elk-wasm.ts";

const repo = new URL("../../", import.meta.url);
const read = (path: string) => new Uint8Array(readFileSync(new URL(path, repo)));

async function electron() {
  const module = await ElkModule.load(read(".build-wasm/elk.wasm"), { stdout: () => {}, stderr: () => {} });
  const m = module.createMachine();
  m.setROM(ROM.os, read("Sources/ElkROMs/ROMs/os100.rom"));
  m.setROM(ROM.basic, read("Sources/ElkROMs/ROMs/basic2.rom"));
  m.powerOn();
  for (let i = 0; i < 15; i++) m.run(200_000);
  return m;
}

test("boots to BASIC and types", async () => {
  const m = await electron();
  assert.match(m.screenText(), /Acorn Electron/);
  m.type("PRINT 6*7\n");
  for (let i = 0; i < 10; i++) m.run(200_000);
  assert.match(m.screenText(), /42/);
  assert.ok(m.frameCount > 0);
  assert.equal(m.frame().length, 736 * 576 * 4);
});

test("loads a tape", async () => {
  const m = await electron();
  m.insertTape(TapeFormat.uef, read("Tests/ElkCoreTests/Resources/tapes/pugwash.uef"));
  m.type('CHAIN ""\n');
  let motor = false;
  for (let i = 0; i < 400 && !/Pugwash Tune/.test(m.screenText()); i++) {
    m.run(200_000);
    if (m.status & Status.cassetteMotor) motor = true;
  }
  assert.ok(motor);
  assert.match(m.screenText(), /Pugwash Tune/);
});

test("makes sound and keeps state", async () => {
  const m = await electron();
  m.startAudio(48_000);
  m.type("A%=99:VDU 7\n");
  for (let i = 0; i < 10; i++) m.run(200_000);
  const samples = m.readAudio(48_000);
  assert.ok(samples.some((s) => s !== 0));
  const state = m.saveState();
  const other = await electron();
  other.restoreState(state);
  other.type("PRINT A%\n");
  for (let i = 0; i < 10; i++) other.run(200_000);
  assert.match(other.screenText(), /99/);
});
