// The Electron's keyboard matrix (bit << 4 | column, as ElkCore's ElkKey
// has it), and how the host's keys press it: KeyboardTranslator, after
// MacBeeb's, either by the characters the host's layout types (Shift-8
// types "*", as in the Mac app by default) or by position (a key is where
// it is on an Electron: Shift-8 types "("), pressing or releasing the
// Electron's SHIFT, CTRL and FUNC as each key needs.
//
// As in the Mac app: Option (Alt) is FUNC, F1 to F10 are FUNC with 1 to 0,
// Tab and End are COPY, and F12 is BREAK.

export const ELK = {
  right: 0x00, copy: 0x10, space: 0x30,
  left: 0x01, down: 0x11, returnKey: 0x21, delete: 0x31,
  minus: 0x02, up: 0x12, colon: 0x22,
  digit0: 0x03, p: 0x13, semicolon: 0x23, slash: 0x33,
  digit9: 0x04, o: 0x14, l: 0x24, stop: 0x34,
  digit8: 0x05, i: 0x15, k: 0x25, comma: 0x35,
  digit7: 0x06, u: 0x16, j: 0x26, m: 0x36,
  digit6: 0x07, y: 0x17, h: 0x27, n: 0x37,
  digit5: 0x08, t: 0x18, g: 0x28, b: 0x38,
  digit4: 0x09, r: 0x19, f: 0x29, v: 0x39,
  digit3: 0x0a, e: 0x1a, d: 0x2a, c: 0x3a,
  digit2: 0x0b, w: 0x1b, s: 0x2b, x: 0x3b,
  digit1: 0x0c, q: 0x1c, a: 0x2c, z: 0x3c,
  escape: 0x0d, func: 0x1d, ctrl: 0x2d, shift: 0x3d,
  breakKey: 0x7f,
} as const;

const letters = "abcdefghijklmnopqrstuvwxyz";
const letterKeys = [...letters].map((l) => ELK[l as keyof typeof ELK]);
const digitKeys = [ELK.digit0, ELK.digit1, ELK.digit2, ELK.digit3, ELK.digit4, ELK.digit5, ELK.digit6, ELK.digit7, ELK.digit8, ELK.digit9];

/** The modifiers a key can need held (true) or let go (false). */
export type Modifier = "shift" | "ctrl" | "func";
export type Force = Partial<Record<Modifier, boolean>>;
const modifierKey: Record<Modifier, number> = { shift: ELK.shift, ctrl: ELK.ctrl, func: ELK.func };

/** KeyboardEvent.code to Electron key, by position. */
export const keyMap: Record<string, number> = {
  ...Object.fromEntries([...letters].map((l) => [`Key${l.toUpperCase()}`, ELK[l as keyof typeof ELK]])),
  ...Object.fromEntries(digitKeys.map((key, d) => [`Digit${d}`, key])),
  // The number row goes on as the Electron's does: - = then ← ^ ~.
  Minus: ELK.minus, Equal: ELK.left,
  // QWERTY row: ... P, then ↑ £ {, ↓ _ } and COPY [ ].
  BracketLeft: ELK.up, BracketRight: ELK.down, Backslash: ELK.copy,
  // ASDF row: ... L, then ; + and : *.
  Semicolon: ELK.semicolon, Quote: ELK.colon, IntlHash: ELK.copy,
  Comma: ELK.comma, Period: ELK.stop, Slash: ELK.slash, Space: ELK.space, IntlBackslash: ELK.right,
  Enter: ELK.returnKey, NumpadEnter: ELK.returnKey, Backspace: ELK.delete, Delete: ELK.delete,
  Tab: ELK.copy, End: ELK.copy, Escape: ELK.escape, CapsLock: ELK.func,
  ShiftLeft: ELK.shift, ShiftRight: ELK.shift, ControlLeft: ELK.ctrl, ControlRight: ELK.ctrl,
  AltLeft: ELK.func, AltRight: ELK.func,
  ArrowUp: ELK.up, ArrowDown: ELK.down, ArrowLeft: ELK.left, ArrowRight: ELK.right,
  F12: ELK.breakKey,
};

/** F1 to F10: FUNC with 1 to 0. */
const functionKeys: Record<string, number> = Object.fromEntries(
  [1, 2, 3, 4, 5, 6, 7, 8, 9, 10].map((n) => [`F${n}`, digitKeys[n % 10]]),
);

/** Characters to the key, and the modifiers, that type them on an Electron (ElkKey.forCharacter). */
const symbols: Record<string, [number, Force]> = {
  " ": [ELK.space, {}], "!": [ELK.digit1, { shift: true }], '"': [ELK.digit2, { shift: true }],
  "#": [ELK.digit3, { shift: true }], $: [ELK.digit4, { shift: true }], "%": [ELK.digit5, { shift: true }],
  "&": [ELK.digit6, { shift: true }], "'": [ELK.digit7, { shift: true }], "(": [ELK.digit8, { shift: true }],
  ")": [ELK.digit9, { shift: true }], "@": [ELK.digit0, { shift: true }],
  "*": [ELK.colon, { shift: true }], ":": [ELK.colon, { shift: false }],
  "+": [ELK.semicolon, { shift: true }], ";": [ELK.semicolon, { shift: false }],
  ",": [ELK.comma, { shift: false }], "<": [ELK.comma, { shift: true }],
  "-": [ELK.minus, { shift: false }], "=": [ELK.minus, { shift: true }],
  ".": [ELK.stop, { shift: false }], ">": [ELK.stop, { shift: true }],
  "/": [ELK.slash, { shift: false }], "?": [ELK.slash, { shift: true }],
  // The symbols on the cursor keys and COPY.
  "|": [ELK.right, { shift: true, ctrl: false }], "\\": [ELK.right, { shift: false, ctrl: true }],
  "^": [ELK.left, { shift: true, ctrl: false }], "~": [ELK.left, { shift: false, ctrl: true }],
  _: [ELK.down, { shift: true, ctrl: false }], "}": [ELK.down, { shift: false, ctrl: true }],
  "£": [ELK.up, { shift: true, ctrl: false }], "{": [ELK.up, { shift: false, ctrl: true }],
  "[": [ELK.copy, { shift: true, ctrl: false }], "]": [ELK.copy, { shift: false, ctrl: true }],
};

/** How a character is typed on an Electron, or null if it can't be. */
export function forCharacter(character: string): [number, Force] | null {
  if (character.length !== 1) return null;
  const c = character.charCodeAt(0);
  // Letters follow SHIFT and CAPS LK, as on both machines.
  if (c >= 0x61 && c <= 0x7a) return [letterKeys[c - 0x61], {}];
  if (c >= 0x41 && c <= 0x5a) return [letterKeys[c - 0x41], {}];
  if (c >= 0x30 && c <= 0x39) return [digitKeys[c - 0x30], { shift: false }];
  return symbols[character] ?? null;
}

/** Keys that type characters (so the layout decides what they type). */
const characterKey = /^(Key[A-Z]|Digit[0-9]|Minus|Equal|BracketLeft|BracketRight|Semicolon|Quote|Backquote|Backslash|IntlBackslash|IntlHash|IntlYen|Comma|Period|Slash)$/;

export type KeyboardMode = "layout" | "positional";
export type KeyAction = { code: number; down: boolean };
type HostKey = { code: string; key: string; ctrlKey: boolean; altKey?: boolean };

/** Host key events to Electron key presses, tracking what's held so releases match presses. */
export class KeyboardTranslator {
  mode: KeyboardMode;
  /** Electron keys held, by host key (KeyboardEvent.code), and the modifiers each forces. */
  private held = new Map<string, { key: number; force: Force }>();

  constructor(mode: KeyboardMode = "layout") {
    this.mode = mode;
  }

  /** The Electron key a press of `event` means, and the modifiers it forces. */
  translate(event: HostKey): { key: number; force: Force } | null {
    if (event.code in functionKeys) return { key: functionKeys[event.code], force: { func: true, shift: false } };
    if (this.mode === "layout" && !event.ctrlKey && !event.altKey && characterKey.test(event.code)) {
      const typed = forCharacter(event.key);
      if (typed) return { key: typed[0], force: typed[1] };
    }
    const key = keyMap[event.code];
    return key === undefined ? null : { key, force: {} };
  }

  keyDown(event: HostKey & { repeat: boolean }): KeyAction[] {
    // The Electron does its own auto-repeat.
    if (event.repeat || this.held.has(event.code)) return [];
    const translated = this.translate(event);
    if (!translated) return [];
    this.held.set(event.code, translated);
    if (this.isModifier(translated.key)) {
      // A modifier another held key is forcing waits until that's let go.
      const modifier = this.modifierFor(translated.key)!;
      return this.forced(modifier) === null ? [{ code: translated.key, down: true }] : [];
    }
    const actions: KeyAction[] = [];
    for (const [modifier, down] of Object.entries(translated.force) as [Modifier, boolean][]) {
      actions.push({ code: modifierKey[modifier], down });
    }
    actions.push({ code: translated.key, down: true });
    return actions;
  }

  keyUp(event: { code: string }): KeyAction[] {
    const held = this.held.get(event.code);
    if (!held) return [];
    this.held.delete(event.code);
    if (this.isModifier(held.key)) {
      const modifier = this.modifierFor(held.key)!;
      return this.forced(modifier) === null ? [{ code: held.key, down: this.state(modifier) }] : [];
    }
    const actions: KeyAction[] = [{ code: held.key, down: false }];
    for (const modifier of Object.keys(held.force) as Modifier[]) {
      actions.push({ code: modifierKey[modifier], down: this.state(modifier) });
    }
    return actions;
  }

  /** Forget everything held (the machine releases its keys separately). */
  reset() {
    this.held.clear();
  }

  get holding(): boolean {
    return this.held.size > 0;
  }

  private isModifier(key: number): boolean {
    return key === ELK.shift || key === ELK.ctrl || key === ELK.func;
  }

  private modifierFor(key: number): Modifier | null {
    return key === ELK.shift ? "shift" : key === ELK.ctrl ? "ctrl" : key === ELK.func ? "func" : null;
  }

  /** What the last held key forcing `modifier` wants (null: none is). */
  private forced(modifier: Modifier): boolean | null {
    let value: boolean | null = null;
    for (const h of this.held.values()) if (h.force[modifier] !== undefined) value = h.force[modifier]!;
    return value;
  }

  /** `modifier` as the Electron should see it now: forced, or held on the host. */
  private state(modifier: Modifier): boolean {
    return this.forced(modifier) ?? [...this.held.values()].some((h) => h.key === modifierKey[modifier]);
  }
}
