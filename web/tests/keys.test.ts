// The keyboard translator: characters as the host's layout types them, by
// position, and the modifiers Electron keys need.

import assert from "node:assert/strict";
import { test } from "node:test";
import { ELK, KeyboardTranslator } from "../src/keys.ts";

const down = (t: KeyboardTranslator, code: string, key: string, mods: { ctrlKey?: boolean; altKey?: boolean } = {}) =>
  t.keyDown({ code, key, ctrlKey: false, altKey: false, repeat: false, ...mods });

test("layout: Shift-8 types * (SHIFT and :)", () => {
  const t = new KeyboardTranslator("layout");
  assert.deepEqual(down(t, "ShiftLeft", "Shift"), [{ code: ELK.shift, down: true }]);
  assert.deepEqual(down(t, "Digit8", "*"), [{ code: ELK.shift, down: true }, { code: ELK.colon, down: true }]);
  assert.deepEqual(t.keyUp({ code: "Digit8" }), [{ code: ELK.colon, down: false }, { code: ELK.shift, down: true }]);
  assert.deepEqual(t.keyUp({ code: "ShiftLeft" }), [{ code: ELK.shift, down: false }]);
});

test("layout: a quote with Shift held lets SHIFT go for 7", () => {
  const t = new KeyboardTranslator("layout");
  down(t, "ShiftLeft", "Shift");
  // Shift-' is " on a US layout: SHIFT and 2 on an Electron.
  assert.deepEqual(down(t, "Quote", '"'), [{ code: ELK.shift, down: true }, { code: ELK.digit2, down: true }]);
});

test("layout: backslash is CTRL and →", () => {
  const t = new KeyboardTranslator("layout");
  assert.deepEqual(down(t, "Backslash", "\\"), [
    { code: ELK.shift, down: false }, { code: ELK.ctrl, down: true }, { code: ELK.right, down: true },
  ]);
  assert.deepEqual(t.keyUp({ code: "Backslash" }), [
    { code: ELK.right, down: false }, { code: ELK.shift, down: false }, { code: ELK.ctrl, down: false },
  ]);
});

test("positional: Shift-8 is SHIFT and 8, typing (", () => {
  const t = new KeyboardTranslator("positional");
  down(t, "ShiftLeft", "Shift");
  assert.deepEqual(down(t, "Digit8", "*"), [{ code: ELK.digit8, down: true }]);
});

test("F1 is FUNC and 1; F12 is BREAK; Option is FUNC", () => {
  const t = new KeyboardTranslator();
  assert.deepEqual(down(t, "F1", "F1"), [
    { code: ELK.func, down: true }, { code: ELK.shift, down: false }, { code: ELK.digit1, down: true },
  ]);
  t.keyUp({ code: "F1" });
  assert.deepEqual(down(t, "F12", "F12"), [{ code: ELK.breakKey, down: true }]);
  assert.deepEqual(down(t, "AltLeft", "Alt", { altKey: true }), [{ code: ELK.func, down: true }]);
});

test("letters follow Shift; repeats are ignored", () => {
  const t = new KeyboardTranslator();
  assert.deepEqual(down(t, "KeyA", "a"), [{ code: ELK.a, down: true }]);
  assert.deepEqual(t.keyDown({ code: "KeyA", key: "a", ctrlKey: false, repeat: true }), []);
});
