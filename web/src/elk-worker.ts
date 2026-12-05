// The emulation worker: owns the WebAssembly module and the Electron, and
// keeps it to the Electron's speed by the browser's monotonic clock. The
// page sends it input and control messages, in order; it draws frames to
// the page's OffscreenCanvas (or sends them to the page to draw) and sends
// the sound to the page's AudioWorklet. After MacBeeb's beeb-worker.ts,
// with one machine.
//
// Time: the machine runs in batches, each for the real time since the last
// (2,000 cycles a millisecond). A hidden tab pauses; after a stall at most
// 100ms is caught up. With fast tapes on, it runs flat out (as much as fits
// in each tick) while the cassette motor runs.
//
// Keys: presses and releases are queued, in order, each applied at a cycle
// between batches: a release at least 40ms of Electron time after its
// press, a press 20ms after the release before it, so the OS's keyboard
// scan sees every key however quickly the host sent them.

import { ElkModule, type ElkMachine, Memory, Plus3, ROM, Status, WasiExit } from "./elk-wasm.ts";
import type { FromWorker, Hardware, ROMName, Stats, ToWorker } from "./messages.ts";

const CYCLES_PER_MS = 2000;
const MAX_CATCH_UP_MS = 100;
const TICK_MS = 5;
/** How long a tick may run flat out while a tape loads. */
const FAST_BUDGET_MS = 12;
const KEY_HOLD_CYCLES = 40 * CYCLES_PER_MS;
const KEY_GAP_CYCLES = 20 * CYCLES_PER_MS;

const romSlots: Record<ROMName, ROM> = { os: ROM.os, basic: ROM.basic, plus1: ROM.plus1, adfs: ROM.adfs, dfs: ROM.dfs };

let module: ElkModule | null = null;
let machine: ElkMachine | null = null;
let generation = -1;
let context: OffscreenCanvasRenderingContext2D | null = null;
let sendsFrames = false;
let drawnFrame = -1;

let keys: { code: number; down: boolean }[] = [];
const pressedAt = new Map<number, number>();
let lastReleaseAt = -Infinity;

let paused = false;
let hidden = false;
let fastTape = true;
const joysticks = [{ x: 0, y: 0, fire: false }, { x: 0, y: 0, fire: false }];
let audio: { port: MessagePort; rate: number } | null = null;

let lastTick = 0;
let owed = 0;
const window_ = { started: 0, drawn: 0, fieldsAt: 0, executed: 0, audio: 0, runs: [] as number[] };
let droppedMs = 0;

function post(message: FromWorker, transfer: Transferable[] = []) {
  (self as unknown as Worker).postMessage(message, transfer);
}

function fail(error: unknown) {
  const fatal = module?.failed != null || error instanceof WasiExit;
  post({ type: "error", message: error instanceof Error ? error.message : String(error), fatal });
  if (fatal) machine = null;
}

/** The machine, if a message is for the one running now. */
const current = (message: { generation: number }) => (machine && message.generation === generation ? machine : null);

function forgetKeys() {
  keys = [];
  pressedAt.clear();
  lastReleaseAt = -Infinity;
}

/** Applies the key events that are due; returns cycles until the next (Infinity: none). */
function applyKeys(): number {
  while (machine && keys.length) {
    const event = keys[0];
    const now = machine.cycles;
    const due = event.down ? lastReleaseAt + KEY_GAP_CYCLES : (pressedAt.get(event.code) ?? -Infinity) + KEY_HOLD_CYCLES;
    if (now < due) return Math.ceil(due - now);
    keys.shift();
    machine.setKey(event.code, event.down);
    if (event.down) {
      pressedAt.set(event.code, now);
    } else {
      pressedAt.delete(event.code);
      lastReleaseAt = now;
    }
  }
  return Infinity;
}

/** Runs `cycles`, splitting at key events; returns how many ran. */
function run(cycles: number): number {
  let ran = 0;
  while (machine && ran < cycles) {
    const piece = Math.min(cycles - ran, applyKeys());
    const done = machine.run(piece);
    ran += done;
    if (done < piece) break;
  }
  applyKeys();
  return ran;
}

function present() {
  if (!machine) return;
  const count = machine.frameCount;
  if (count === drawnFrame) return;
  drawnFrame = count;
  const pixels = machine.frame();
  if (context) {
    context.putImageData(new ImageData(pixels, module!.videoWidth, module!.videoHeight), 0, 0);
  } else if (sendsFrames) {
    const copy = pixels.slice().buffer;
    post({ type: "frame", generation, frame: copy }, [copy]);
  }
  window_.drawn++;
}

function pumpAudio() {
  if (!audio || !machine) return;
  const samples = machine.readAudio(16384);
  if (samples.length === 0) return;
  window_.audio += samples.length;
  audio.port.postMessage(samples, [samples.buffer]);
}

function tick() {
  setTimeout(tick, TICK_MS);
  const now = performance.now();
  let elapsed = now - lastTick;
  lastTick = now;
  if (!machine || paused || hidden) {
    owed = 0;
    return;
  }
  try {
    if (elapsed > MAX_CATCH_UP_MS) {
      droppedMs += elapsed - MAX_CATCH_UP_MS;
      elapsed = MAX_CATCH_UP_MS;
    }
    owed += elapsed * CYCLES_PER_MS;
    const requested = Math.min(Math.floor(owed), 20_000_000);
    const started = performance.now();
    if (requested > 0) {
      const ran = run(requested);
      owed = ran < requested ? 0 : owed - ran;
      window_.executed += ran;
    }
    // Loading a tape: on, flat out, for the rest of the budget (the sound
    // made meanwhile is dropped: it'd be minutes of tape noise).
    if (fastTape && machine && machine.status & Status.cassetteMotor) {
      while (machine && performance.now() - started < FAST_BUDGET_MS && machine.status & Status.cassetteMotor) {
        window_.executed += run(20_000);
      }
      if (audio) machine?.readAudio(1 << 20);
    }
    window_.runs.push(performance.now() - started);
    present();
    pumpAudio();
    if (now - window_.started >= 500) report(now);
  } catch (error) {
    fail(error);
  }
}

function report(now: number) {
  const seconds = (now - window_.started) / 1000;
  const runs = window_.runs.sort((a, b) => a - b);
  const fields = machine?.frameCount ?? 0;
  const stats: Stats = {
    drawnPerSecond: window_.drawn / seconds,
    fieldsPerSecond: Math.max(0, fields - window_.fieldsAt) / seconds,
    speed: window_.executed / seconds / (CYCLES_PER_MS * 1000),
    runMedian: runs.length ? runs[runs.length >> 1] : 0,
    memoryBytes: module?.memory.buffer.byteLength ?? 0,
    droppedMs,
    audioPerSecond: window_.audio / seconds,
  };
  const status = machine ? { generation, cycles: machine.cycles, lights: machine.status, tape: machine.tape } : null;
  post({ type: "status", running: !paused && !hidden, machine: status, stats });
  Object.assign(window_, { started: now, drawn: 0, fieldsAt: fields, executed: 0, audio: 0, runs: [] });
}

/** A new machine (a power on), or the same one reconfigured, as the page asks. */
function attach(m: ElkMachine) {
  machine = m;
  forgetKeys();
  drawnFrame = -1;
  owed = 0;
  if (audio) m.startAudio(audio.rate);
  for (const [index, stick] of joysticks.entries()) m.setJoystick(index as 0 | 1, stick.x, stick.y, stick.fire);
}

function configure(m: ElkMachine, hardware: Hardware) {
  m.configure(hardware.memory ?? Memory.none, hardware.plus1, hardware.plus3 ?? Plus3.none);
}

async function handle(message: ToWorker) {
  switch (message.type) {
    case "init": {
      const wasi = { stdout: (t: string) => console.log(t), stderr: (t: string) => console.warn(t) };
      const response = await fetch(message.wasmUrl);
      if (!response.ok) throw new Error(`couldn't fetch the emulator (${response.status})`);
      module = await ElkModule.load(await response.arrayBuffer(), wasi);
      post({ type: "ready", abi: module.call("elk_abi_version") });
      lastTick = performance.now();
      window_.started = lastTick;
      tick();
      break;
    }
    case "canvas":
      context = message.canvas?.getContext("2d") ?? null;
      sendsFrames = !message.canvas;
      break;
    case "power": {
      if (!module) throw new Error("the emulator hasn't loaded");
      // A fresh machine, with the old one's tape and discs moved across.
      const m = machine ?? module.createMachine();
      for (const [name, bytes] of Object.entries(message.roms) as [ROMName, ArrayBuffer][]) {
        m.setROM(romSlots[name], new Uint8Array(bytes));
      }
      configure(m, message.hardware);
      m.powerOn();
      generation = message.generation;
      attach(m);
      post({ type: "powered", generation });
      break;
    }
    case "configure": {
      const m = machine;
      if (!m) break;
      configure(m, message.hardware);
      generation = message.generation;
      attach(m);
      post({ type: "powered", generation });
      break;
    }
    case "reset":
      current(message)?.reset(message.kind);
      if (message.kind === 0) forgetKeys();
      break;
    case "key":
      if (current(message)) keys.push({ code: message.code, down: message.down });
      break;
    case "releaseKeys":
      if (current(message)) {
        forgetKeys();
        machine!.releaseAllKeys();
      }
      break;
    case "type":
      current(message)?.type(message.text);
      break;
    case "insertTape":
      current(message)?.insertTape(message.format, new Uint8Array(message.bytes));
      break;
    case "ejectTape":
      current(message)?.ejectTape();
      break;
    case "rewindTape":
      current(message)?.rewindTape();
      break;
    case "fastTape":
      fastTape = message.on;
      break;
    case "insertDisc":
      current(message)?.insertDisc(message.drive, message.format, new Uint8Array(message.bytes));
      break;
    case "ejectDisc":
      current(message)?.ejectDisc(message.drive);
      break;
    case "exportDisc":
    case "saveState": {
      const m = current(message);
      try {
        if (!m) throw new Error("the Electron isn't on");
        const bytes = message.type === "saveState" ? m.saveState() : m.exportDisc(message.drive, message.format);
        const copy = bytes.slice().buffer;
        post({ type: "result", id: message.id, bytes: copy }, [copy]);
      } catch (error) {
        post({ type: "result", id: message.id, error: (error as Error).message });
      }
      break;
    }
    case "restoreState": {
      const m = current(message);
      if (!m) break;
      m.restoreState(new Uint8Array(message.bytes));
      attach(m);
      post({ type: "restored", generation, hardware: m.hardware });
      break;
    }
    case "joystick":
      joysticks[message.index] = { x: message.x, y: message.y, fire: message.fire };
      machine?.setJoystick(message.index, message.x, message.y, message.fire);
      break;
    case "audio":
      audio = { port: message.port, rate: message.rate };
      machine?.startAudio(message.rate);
      break;
    case "pause":
      paused = message.paused;
      break;
    case "hidden":
      hidden = message.hidden;
      break;
    case "query": {
      const m = current(message);
      post({ type: "result", id: message.id, text: m ? m.screenText() : "", error: m ? undefined : "the Electron isn't on" });
      break;
    }
  }
}

// Messages are handled one at a time, in order (init is the only one that waits).
let queue = Promise.resolve();
self.onmessage = (event: MessageEvent<ToWorker>) => {
  queue = queue.then(() => handle(event.data)).catch(fail);
};
