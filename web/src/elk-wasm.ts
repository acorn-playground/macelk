// A typed wrapper around the ElkWasm ABI (Sources/ElkWasm/Exports.swift):
// loading the module, and passing bytes in and out of its linear memory.
// No DOM, no Node APIs, so the browser and Node (the tests) share it.
// After MacBeeb's beeb-wasm.ts.

import { Wasi, WasiExit, type WasiOptions } from "./wasi.ts";

export { WasiExit };

/** The ABI version this wrapper speaks. */
export const ABI_VERSION = 1;

/** The ROMs elk_set_rom takes. */
export const ROM = { os: 0, basic: 1, plus1: 2, adfs: 3, dfs: 4, mrbOS: 5, soundExpansion: 6, tube: 7 } as const;
export type ROM = (typeof ROM)[keyof typeof ROM];

export const Memory = { none: 0, turbo: 1, masterRAMBoardTurbo: 2, masterRAMBoardShadow: 3 } as const;
export type Memory = (typeof Memory)[keyof typeof Memory];

/** The Plus 3: none, with ADFS, or with ADFS and ACP's DFS (for DFS discs). */
export const Plus3 = { none: 0, adfs: 1, adfsAndDFS: 2 } as const;
export type Plus3 = (typeof Plus3)[keyof typeof Plus3];

export const TapeFormat = { uef: 0, csw: 1 } as const;
export type TapeFormat = (typeof TapeFormat)[keyof typeof TapeFormat];

export const DiscFormat = { ssd: 0, dsd: 1, adf: 2, adl: 3 } as const;
export type DiscFormat = (typeof DiscFormat)[keyof typeof DiscFormat];

export const Reset = { power: 0, break: 1, shiftBreak: 2 } as const;
export type Reset = (typeof Reset)[keyof typeof Reset];

export const Status = { on: 1, stoppedByDebugger: 2, capsLock: 4, cassetteMotor: 8, disc: 16 } as const;

/** A failure the module reported (its status code and message). */
export class ElkError extends Error {
  status: number;
  constructor(status: number, message: string) {
    super(message);
    this.status = status;
  }
}

export const StatusCode = {
  invalidHandle: -1,
  invalidArgument: -2,
  notReady: -3,
  badData: -4,
  unsupported: -5,
  limitReached: -6,
} as const;

interface Exports {
  memory: WebAssembly.Memory;
  _initialize(): void;
  [name: string]: any;
}

/** One instance of the module: its machines share its memory. */
export class ElkModule {
  readonly exports: Exports;
  readonly wasi: Wasi;
  /** Set once the module has trapped: it can't be trusted after that. */
  failed: unknown = null;

  private constructor(exports: Exports, wasi: Wasi) {
    this.exports = exports;
    this.wasi = wasi;
  }

  static async load(source: BufferSource | WebAssembly.Module, options: WasiOptions = {}): Promise<ElkModule> {
    const wasi = new Wasi(options);
    const imports = { wasi_snapshot_preview1: wasi.imports };
    const api = WebAssembly as any;
    const instance: WebAssembly.Instance =
      source instanceof WebAssembly.Module ? await api.instantiate(source, imports) : (await api.instantiate(source, imports)).instance;
    const exports = instance.exports as unknown as Exports;
    wasi.memory = exports.memory;
    exports._initialize();
    const module = new ElkModule(exports, wasi);
    const version = module.call("elk_abi_version");
    if (version !== ABI_VERSION) throw new Error(`the module speaks ElkWasm ABI ${version}, not ${ABI_VERSION}`);
    return module;
  }

  /** Calls an export, noting a trap (a Swift runtime failure). */
  call(name: string, ...args: (number | bigint)[]): any {
    if (this.failed) throw new Error("the WebAssembly module failed earlier and can't be used", { cause: this.failed });
    try {
      return this.exports[name](...args);
    } catch (error) {
      this.failed = error;
      throw error;
    }
  }

  /** Throws the module's error for a negative status. */
  check(status: number): number {
    if (status >= 0) return status;
    const pointer = this.call("elk_error_ptr");
    const length = this.call("elk_error_len");
    throw new ElkError(status, new TextDecoder().decode(this.bytes(pointer, length)));
  }

  get memory(): WebAssembly.Memory {
    return this.exports.memory;
  }

  /** Bytes in linear memory: a view, valid until memory grows. */
  bytes(pointer: number, length: number): Uint8Array {
    return new Uint8Array(this.memory.buffer, pointer, length);
  }

  /** Copies `data` into module memory for the length of `body`. */
  withBytes<T>(data: Uint8Array, body: (pointer: number, length: number) => T): T {
    if (data.length === 0) return body(0, 0);
    const pointer = this.call("elk_alloc", data.length);
    if (!pointer) throw new ElkError(StatusCode.limitReached, "out of WebAssembly memory");
    try {
      this.bytes(pointer, data.length).set(data);
      return body(pointer, data.length);
    } finally {
      this.call("elk_free", pointer);
    }
  }

  /** Scratch memory of `size` bytes for the length of `body`. */
  withScratch<T>(size: number, body: (pointer: number) => T): T {
    const pointer = this.call("elk_alloc", Math.max(size, 1));
    if (!pointer) throw new ElkError(StatusCode.limitReached, "out of WebAssembly memory");
    try {
      return body(pointer);
    } finally {
      this.call("elk_free", pointer);
    }
  }

  /** A copy of the result buffer's first `length` bytes. */
  result(length: number): Uint8Array {
    return this.bytes(this.call("elk_result_ptr"), length).slice();
  }

  createMachine(): ElkMachine {
    return new ElkMachine(this, this.check(this.call("elk_create")));
  }

  readonly videoWidth = 736;
  readonly videoHeight = 576;
}

/** An Electron in the module, by handle. */
export class ElkMachine {
  readonly module: ElkModule;
  readonly handle: number;
  private released = false;

  constructor(module: ElkModule, handle: number) {
    this.module = module;
    this.handle = handle;
  }

  private call(name: string, ...args: number[]): number {
    if (this.released) throw new ElkError(StatusCode.invalidHandle, "the machine has been released");
    return this.module.check(this.module.call(name, this.handle, ...args));
  }

  release() {
    if (this.released) return;
    this.call("elk_release");
    this.released = true;
  }

  /** A ROM (the OS and BASIC must be 16K; an empty one removes the others). Power cycles a machine that's on. */
  setROM(which: ROM, rom: Uint8Array) {
    this.module.withBytes(rom, (p, n) => this.call("elk_set_rom", which, p, n));
  }

  /** What's fitted. Power cycles a machine that's on (the tape and discs stay in). */
  configure(memory: Memory, plus1: boolean, plus3: Plus3) {
    this.call("elk_configure", memory, plus1 ? 1 : 0, plus3);
  }

  /** What's fitted (as configure takes it): after restoreState, say. */
  get hardware(): { memory: Memory; plus1: boolean; plus3: Plus3 } {
    const v = this.call("elk_hardware");
    return { memory: (v & 15) as Memory, plus1: ((v >> 4) & 1) === 1, plus3: ((v >> 8) & 15) as Plus3 };
  }

  powerOn() {
    this.call("elk_power_on");
  }

  reset(kind: Reset) {
    this.call("elk_reset", kind);
  }

  /** Runs up to `cycles` 2MHz cycles (at most 20,000,000); returns how many ran. */
  run(cycles: number): number {
    return this.call("elk_run", cycles);
  }

  get cycles(): number {
    return this.module.call("elk_cycles", this.handle);
  }

  get status(): number {
    return this.call("elk_status");
  }

  /** A key in the matrix (bit << 4 | column; 0x7F Break), now. */
  setKey(code: number, down: boolean) {
    this.call("elk_set_key", code, down ? 1 : 0);
  }

  releaseAllKeys() {
    this.call("elk_release_all_keys");
  }

  /** Types text a key at a time as the machine runs ("\n" is Return). */
  type(text: string) {
    this.module.withBytes(new TextEncoder().encode(text), (p, n) => this.call("elk_type", p, n));
  }

  get isTyping(): boolean {
    return this.call("elk_is_typing") === 1;
  }

  /** The Plus 1's joystick 0 or 1: x and y from -1 (left, down) to 1 (right, up). */
  setJoystick(index: 0 | 1, x: number, y: number, fire: boolean) {
    this.call("elk_set_joystick", index, x, y, fire ? 1 : 0);
  }

  insertTape(format: TapeFormat, file: Uint8Array) {
    this.module.withBytes(file, (p, n) => this.call("elk_insert_tape", format, p, n));
  }

  ejectTape() {
    this.call("elk_eject_tape");
  }

  rewindTape() {
    this.call("elk_rewind_tape");
  }

  /** Where the tape is, and how long it is, in seconds (null if there's none). */
  get tape(): { elapsed: number; duration: number } | null {
    const duration = this.module.call("elk_tape_duration", this.handle);
    if (duration < 0) return null;
    return { elapsed: this.module.call("elk_tape_elapsed", this.handle), duration };
  }

  insertDisc(drive: 0 | 1, format: DiscFormat, image: Uint8Array) {
    this.module.withBytes(image, (p, n) => this.call("elk_insert_disc", drive, format, p, n));
  }

  ejectDisc(drive: 0 | 1) {
    this.call("elk_eject_disc", drive);
  }

  /** The disc in a drive, with anything the Electron wrote to it. */
  exportDisc(drive: 0 | 1, format: DiscFormat): Uint8Array {
    return this.module.result(this.call("elk_export_disc", drive, format));
  }

  get frameCount(): number {
    return this.call("elk_video_frame_count");
  }

  /** The last frame's RGBA pixels: a view into module memory, valid until the next call. */
  frame(): Uint8ClampedArray<ArrayBuffer> {
    const pointer = this.module.call("elk_video_frame", this.handle);
    const length = this.module.videoWidth * this.module.videoHeight * 4;
    return new Uint8ClampedArray(this.module.memory.buffer as ArrayBuffer, pointer, length);
  }

  get frameHash(): number {
    return this.module.call("elk_video_frame_hash", this.handle) >>> 0;
  }

  screenText(): string {
    return new TextDecoder().decode(this.module.result(this.call("elk_screen_text")));
  }

  /** Makes sound at `rate` samples a second for readAudio (0 stops it). */
  startAudio(rate: number) {
    this.call("elk_audio_start", rate);
  }

  /** The samples made since the last call (mono, -1 to 1), up to `max`. */
  readAudio(max = 8192): Float32Array {
    return this.module.withScratch(max * 4, (p) => {
      const n = this.call("elk_audio_read", p, max);
      return new Float32Array(this.module.memory.buffer.slice(p, p + n * 4));
    });
  }

  /** The whole machine as a save state (an uncompressed .elkstate). */
  saveState(): Uint8Array {
    return this.module.result(this.call("elk_save_state"));
  }

  restoreState(state: Uint8Array) {
    this.module.withBytes(state, (p, n) => this.call("elk_restore_state", p, n));
  }
}
