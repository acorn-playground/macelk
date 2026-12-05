// The page: hardware, controls, tapes, discs, keyboard, sound and
// joysticks. The Electron itself runs in elk-worker.ts, so this thread only
// handles the UI. The website's play/macelk.html uses the same element ids.

import wasmUrl from "../../.build-wasm/elk.wasm?url";
import workletUrl from "./audio-worklet.ts?worker&url";
import { DiscFormat, Memory, Plus3, Reset, Status, TapeFormat } from "./elk-wasm.ts";
import { KeyboardTranslator, type KeyboardMode } from "./keys.ts";
import type { FromWorker, Hardware, MachineStatus, ROMName, Stats, ToWorker } from "./messages.ts";
import { bundledROM } from "./bundled.ts";

declare global {
  interface Window {
    macelk: {
      screenText(): Promise<string>;
      status(): MachineStatus | null;
      powered(): boolean;
      audioPeak(): number;
      stats(): Stats | null;
      /** A tape (loaded with CHAIN"") or a disc (put in drive 0), as if chosen or dropped. */
      open(file: File): Promise<void>;
    };
  }
}

const $ = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;
const optional = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T | null;

const canvas = $<HTMLCanvasElement>("screen");
const powerButton = $<HTMLButtonElement>("power");
const breakButton = $<HTMLButtonElement>("break");
const pauseButton = $<HTMLButtonElement>("pause");
const stateText = $("state");
const plus1Box = $<HTMLInputElement>("plus1");
const plus3Select = $<HTMLSelectElement>("plus3");
const memorySelect = optional<HTMLSelectElement>("memory");
const keyboardMode = $<HTMLSelectElement>("keyboard-mode");
const lights = { caps: $("light-caps"), tape: $("light-tape"), disc: $("light-disc") };

const tapeFile = $<HTMLInputElement>("tape-file");
const tapeLoad = $<HTMLButtonElement>("tape-load");
const tapeCommand = $<HTMLInputElement>("tape-command");
const tapeRewind = $<HTMLButtonElement>("tape-rewind");
const tapeEject = $<HTMLButtonElement>("tape-eject");
const tapeFast = $<HTMLInputElement>("tape-fast");
const tapeName = $("tape-name");
const tapeProgress = $<HTMLProgressElement>("tape-progress");

const discFile = $<HTMLInputElement>("disc-file");
const discBoot = $<HTMLButtonElement>("disc-boot");
const discEject = $<HTMLButtonElement>("disc-eject");
const discExport = $<HTMLButtonElement>("disc-export");
const discName = $("disc-name");

const typeText = $<HTMLTextAreaElement>("type-text");
const typeButton = $<HTMLButtonElement>("type");
const saveStateButton = $<HTMLButtonElement>("save-state");
const loadState = $<HTMLInputElement>("load-state");

const soundButton = $<HTMLButtonElement>("sound");
const volume = $<HTMLInputElement>("volume");
const soundMeter = optional("sound-meter")?.firstElementChild as HTMLElement | null;
const gamepadsText = $("gamepads");

const errorBar = $("error");
const errorText = $("error-text");
const statsList = optional("stats");

// MARK: The worker

const worker = new Worker(new URL("./elk-worker.ts", import.meta.url), { type: "module" });
const send = (message: ToWorker, transfer: Transferable[] = []) => worker.postMessage(message, transfer);

let ready = false;
let powered = false;
let paused = false;
let generation = 0;
let romsSent = false;
let lastStatus: MachineStatus | null = null;
let lastStats: Stats | null = null;
let audioPeak = 0;
let tape: { name: string; format: TapeFormat } | null = null;
let disc: { name: string; format: DiscFormat } | null = null;

let nextReply = 1;
const replies = new Map<number, (message: Extract<FromWorker, { type: "result" }>) => void>();
function ask(make: (id: number) => ToWorker) {
  const id = nextReply++;
  return new Promise<Extract<FromWorker, { type: "result" }>>((resolve) => {
    replies.set(id, resolve);
    send(make(id));
  });
}

function showError(message: string) {
  errorText.textContent = message;
  errorBar.hidden = false;
}
$("error-dismiss").addEventListener("click", () => (errorBar.hidden = true));

function hardware(): Hardware {
  return {
    memory: (Number(memorySelect?.value ?? 0) as Memory) ?? Memory.none,
    plus1: plus1Box.checked,
    plus3: Number(plus3Select.value) as Plus3,
  };
}

function describe(h: Hardware = hardware()): string {
  const parts = ["Acorn Electron"];
  if (h.plus1) parts.push("Plus 1");
  if (h.plus3 === Plus3.adfs) parts.push("Plus 3");
  if (h.plus3 === Plus3.adfsAndDFS) parts.push("Plus 3 with DFS");
  if (h.memory === Memory.turbo) parts.push("Turbo board");
  return parts.join(", ");
}

/** Switches on (or power cycles) the Electron, with the hardware chosen. */
async function powerOn() {
  generation++;
  powered = false;
  releaseAll();
  const roms: Partial<Record<ROMName, ArrayBuffer>> = {};
  const transfer: ArrayBuffer[] = [];
  if (!romsSent) {
    for (const name of ["os", "basic", "plus1", "adfs", "dfs"] as ROMName[]) {
      const bytes = await bundledROM(name);
      if (!bytes && (name === "os" || name === "basic")) {
        showError(`MacElk's ${name === "os" ? "OS" : "BASIC"} ROM didn't load.`);
        return;
      }
      if (bytes) {
        roms[name] = bytes;
        transfer.push(bytes);
      }
    }
    romsSent = true;
  }
  stateText.textContent = "Switching on…";
  send({ type: "power", generation, roms, hardware: hardware() }, transfer);
}

// MARK: Controls

function updateControls() {
  const on = ready && powered;
  powerButton.disabled = !ready;
  powerButton.textContent = powered ? "Power cycle" : "Power on";
  for (const b of [breakButton, pauseButton, typeButton, saveStateButton, tapeLoad]) b.disabled = !on;
  loadState.disabled = !on;
  tapeRewind.disabled = tapeEject.disabled = !on || !tape;
  const drives = hardware().plus3 !== Plus3.none;
  discFile.disabled = !on;
  discBoot.disabled = !on || !drives;
  discEject.disabled = discExport.disabled = !on || !disc;
  pauseButton.textContent = paused ? "Resume" : "Pause";
  tapeName.textContent = tape ? tape.name : "No tape";
  discName.textContent = !drives ? "No Plus 3: inserting a disc fits one." : disc ? `Drive 0: ${disc.name}` : "Drive 0 is empty.";
}

powerButton.addEventListener("click", () => {
  paused = false;
  send({ type: "pause", paused });
  void powerOn();
  canvas.focus();
});
breakButton.addEventListener("click", () => {
  send({ type: "reset", generation, kind: Reset.break });
  canvas.focus();
});
pauseButton.addEventListener("click", () => {
  paused = !paused;
  send({ type: "pause", paused });
  updateControls();
  if (!paused) canvas.focus();
});

/** New hardware: a power cycle, with the tape (and the disc, if there's still a drive) kept. */
function reconfigure() {
  if (hardware().plus3 === Plus3.none) disc = null;
  if (!powered) {
    updateControls();
    return;
  }
  generation++;
  powered = false;
  releaseAll();
  send({ type: "configure", generation, hardware: hardware() });
  canvas.focus();
}
plus1Box.addEventListener("change", reconfigure);
plus3Select.addEventListener("change", reconfigure);
memorySelect?.addEventListener("change", reconfigure);

// MARK: Files

async function readFile(input: HTMLInputElement): Promise<{ name: string; bytes: ArrayBuffer } | null> {
  const file = input.files?.[0];
  input.value = "";
  if (!file) return null;
  return { name: file.name, bytes: await file.arrayBuffer() };
}

function download(bytes: ArrayBuffer, name: string) {
  const url = URL.createObjectURL(new Blob([bytes]));
  const a = document.createElement("a");
  a.href = url;
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

const extension = (name: string) => name.toLowerCase().split(".").pop() ?? "";

// MARK: Tapes

/** The command that loads a tape: CHAIN"", after *TAPE if a Plus 3 has put the Electron on discs. */
function loadCommand(): string {
  const command = tapeCommand.value.trim() || 'CHAIN""';
  return (hardware().plus3 !== Plus3.none ? "*TAPE\n" : "") + command + "\n";
}

async function insertTape(file: { name: string; bytes: ArrayBuffer }, load: boolean) {
  const kind = extension(file.name);
  if (kind !== "uef" && kind !== "csw") {
    showError(`${file.name} isn't a tape MacElk knows: choose a .uef or a .csw.`);
    return;
  }
  const format = kind === "uef" ? TapeFormat.uef : TapeFormat.csw;
  send({ type: "insertTape", generation, format, bytes: file.bytes }, [file.bytes]);
  tape = { name: file.name, format };
  if (load) send({ type: "type", generation, text: loadCommand() });
  updateControls();
  canvas.focus();
}

tapeFile.addEventListener("change", async () => {
  const file = await readFile(tapeFile);
  if (file && powered) await insertTape(file, false);
});
tapeLoad.addEventListener("click", () => {
  if (!tape) {
    tapeFile.click();
    return;
  }
  send({ type: "type", generation, text: loadCommand() });
  canvas.focus();
});
tapeRewind.addEventListener("click", () => {
  send({ type: "rewindTape", generation });
  canvas.focus();
});
tapeEject.addEventListener("click", () => {
  send({ type: "ejectTape", generation });
  tape = null;
  updateControls();
  canvas.focus();
});
tapeFast.addEventListener("change", () => send({ type: "fastTape", on: tapeFast.checked }));

// MARK: Discs

const discFormats: Record<string, DiscFormat> = { ssd: DiscFormat.ssd, dsd: DiscFormat.dsd, adf: DiscFormat.adf, adl: DiscFormat.adl };

async function insertDisc(file: { name: string; bytes: ArrayBuffer }) {
  const format = discFormats[extension(file.name)];
  if (format === undefined) {
    showError(`${file.name} isn't a disc image MacElk knows: choose an .adf, .adl, .ssd or .dsd.`);
    return;
  }
  // Discs need a Plus 3, and DFS discs ACP's DFS: fit them, and put the disc in after.
  const dfs = format === DiscFormat.ssd || format === DiscFormat.dsd;
  const needed = dfs ? Plus3.adfsAndDFS : Plus3.adfs;
  if (hardware().plus3 === Plus3.none || (dfs && hardware().plus3 !== Plus3.adfsAndDFS)) {
    plus3Select.value = String(needed);
    reconfigure();
    await until(() => powered);
  }
  send({ type: "insertDisc", generation, drive: 0, format, bytes: file.bytes }, [file.bytes]);
  disc = { name: file.name, format };
  updateControls();
  canvas.focus();
}

discFile.addEventListener("change", async () => {
  const file = await readFile(discFile);
  if (file && powered) await insertDisc(file);
});
discBoot.addEventListener("click", () => {
  send({ type: "reset", generation, kind: Reset.shiftBreak });
  canvas.focus();
});
discEject.addEventListener("click", () => {
  send({ type: "ejectDisc", generation, drive: 0 });
  disc = null;
  updateControls();
  canvas.focus();
});
discExport.addEventListener("click", async () => {
  if (!disc) return;
  const reply = await ask((id) => ({ type: "exportDisc", generation, drive: 0, format: disc!.format, id }));
  if (reply.bytes) download(reply.bytes, disc.name);
  else showError(`Couldn't save the disc: ${reply.error}`);
});

/** Resolves once `test` is true (checked every 50ms). */
const until = (test: () => boolean) =>
  new Promise<void>((resolve) => {
    const check = () => (test() ? resolve() : setTimeout(check, 50));
    check();
  });

/** A file chosen or dropped: a tape (loaded), a disc, or a save state. */
async function openFile(file: File) {
  await until(() => powered);
  const contents = { name: file.name, bytes: await file.arrayBuffer() };
  const kind = extension(file.name);
  if (kind === "uef" || kind === "csw") await insertTape(contents, true);
  else if (kind === "elkstate") send({ type: "restoreState", generation, bytes: contents.bytes }, [contents.bytes]);
  else await insertDisc(contents);
}

// Files dropped on the screen, if the page asks (a canvas with data-drop:
// the website does its own, with a sign).
const dropTarget = canvas.closest(".screen-stack") ?? canvas;
if (canvas.dataset.drop !== undefined) dropTarget.addEventListener("dragover", (e) => {
  e.preventDefault();
  (e as DragEvent).dataTransfer!.dropEffect = "copy";
});
if (canvas.dataset.drop !== undefined) dropTarget.addEventListener("drop", (e) => {
  e.preventDefault();
  const file = (e as DragEvent).dataTransfer?.files[0];
  if (file) void openFile(file).catch((error) => showError(String(error)));
});

// MARK: Typing and save states

typeButton.addEventListener("click", () => {
  const text = typeText.value.replace(/\r\n?/g, "\n");
  if (!text) return;
  send({ type: "type", generation, text: text.endsWith("\n") ? text : text + "\n" });
  canvas.focus();
});
saveStateButton.addEventListener("click", async () => {
  const reply = await ask((id) => ({ type: "saveState", generation, id }));
  if (reply.bytes) download(reply.bytes, "Electron.elkstate");
  else showError(`Couldn't save the state: ${reply.error}`);
});
loadState.addEventListener("change", async () => {
  const file = await readFile(loadState);
  if (file) send({ type: "restoreState", generation, bytes: file.bytes }, [file.bytes]);
});

// MARK: Keyboard

const translator = new KeyboardTranslator(keyboardMode.value as KeyboardMode);
keyboardMode.addEventListener("change", () => {
  releaseAll();
  translator.mode = keyboardMode.value as KeyboardMode;
});

function key(event: KeyboardEvent, down: boolean) {
  if (event.metaKey) return;
  // Everything the Electron has a key for is its, not the browser's.
  if (translator.translate(event)) event.preventDefault();
  if (!powered) return;
  for (const action of down ? translator.keyDown(event) : translator.keyUp(event)) {
    send({ type: "key", generation, code: action.code, down: action.down });
  }
}

function releaseAll() {
  if (!translator.holding) return;
  translator.reset();
  send({ type: "releaseKeys", generation });
}

canvas.addEventListener("keydown", (e) => key(e, true));
canvas.addEventListener("keyup", (e) => key(e, false));
canvas.addEventListener("blur", () => {
  releaseAll();
  canvas.classList.remove("focused");
});
canvas.addEventListener("focus", () => canvas.classList.add("focused"));
canvas.addEventListener("pointerdown", () => canvas.focus());
window.addEventListener("blur", releaseAll);
document.addEventListener("visibilitychange", () => {
  if (document.hidden) releaseAll();
  send({ type: "hidden", hidden: document.hidden });
});

// MARK: The screen

let context2d: CanvasRenderingContext2D | null = null;
if (typeof canvas.transferControlToOffscreen === "function") {
  const offscreen = canvas.transferControlToOffscreen();
  send({ type: "canvas", canvas: offscreen }, [offscreen]);
} else {
  context2d = canvas.getContext("2d");
  send({ type: "canvas", canvas: null });
}

// MARK: Sound

let audioContext: AudioContext | null = null;
let gain: GainNode | null = null;

async function startSound() {
  // Created on the click: browsers only let a page start sound when asked.
  audioContext ??= new AudioContext({ latencyHint: "interactive" });
  await audioContext.resume();
  if (!gain) {
    await audioContext.audioWorklet.addModule(workletUrl);
    const node = new AudioWorkletNode(audioContext, "elk-sound", { numberOfInputs: 0, outputChannelCount: [2] });
    gain = audioContext.createGain();
    gain.gain.value = Number(volume.value);
    node.connect(gain).connect(audioContext.destination);
    node.port.onmessage = (e: MessageEvent<{ peak: number }>) => {
      audioPeak = e.data.peak;
      if (soundMeter) soundMeter.style.width = `${Math.min(100, audioPeak * 140)}%`;
    };
    // Samples go from the worker straight to the worklet.
    const channel = new MessageChannel();
    node.port.postMessage({ port: channel.port1 }, [channel.port1]);
    send({ type: "audio", port: channel.port2, rate: audioContext.sampleRate }, [channel.port2]);
  }
}

soundButton.addEventListener("click", async () => {
  const on = soundButton.getAttribute("aria-pressed") !== "true";
  try {
    if (on) await startSound();
    else await audioContext?.suspend();
    soundButton.setAttribute("aria-pressed", String(on));
    soundButton.textContent = on ? "Sound on" : "Sound off";
  } catch (error) {
    showError(`No sound: ${(error as Error).message}`);
  }
  canvas.focus();
});
volume.addEventListener("input", () => {
  if (gain) gain.gain.value = Number(volume.value);
});

// MARK: Joysticks (gamepads, as the Plus 1's)

const sticks = [{ x: 0, y: 0, fire: false }, { x: 0, y: 0, fire: false }];

function pollGamepads() {
  requestAnimationFrame(pollGamepads);
  const pads = (navigator.getGamepads?.() ?? []).filter((p): p is Gamepad => p !== null && p.connected);
  const shown = pads.length === 0
    ? "No gamepads: connect one and press a button to use it as a Plus 1 joystick."
    : pads.slice(0, 2).map((p, i) => `Joystick ${i + 1}: ${p.id.split("(")[0].trim() || "gamepad"}`).join("; ") +
      (plus1Box.checked ? "" : " (fit a Plus 1 to use it)");
  if (gamepadsText.textContent !== shown) gamepadsText.textContent = shown;
  for (let i = 0; i < 2; i++) {
    const pad = pads[i];
    let x = 0, y = 0, fire = false;
    if (pad) {
      x = pad.axes[0] ?? 0;
      y = -(pad.axes[1] ?? 0);
      if (pad.buttons[14]?.pressed) x = -1;
      if (pad.buttons[15]?.pressed) x = 1;
      if (pad.buttons[12]?.pressed) y = 1;
      if (pad.buttons[13]?.pressed) y = -1;
      fire = pad.buttons.slice(0, 4).some((b) => b?.pressed);
      if (Math.abs(x) < 0.08) x = 0;
      if (Math.abs(y) < 0.08) y = 0;
    }
    const last = sticks[i];
    if (Math.abs(last.x - x) > 0.01 || Math.abs(last.y - y) > 0.01 || last.fire !== fire) {
      sticks[i] = { x, y, fire };
      send({ type: "joystick", index: i as 0 | 1, x, y, fire });
    }
  }
}
requestAnimationFrame(pollGamepads);

// MARK: Status

function showStatus(status: MachineStatus | null, running: boolean) {
  const l = status?.lights ?? 0;
  lights.caps.classList.toggle("on", (l & Status.capsLock) !== 0);
  lights.tape.classList.toggle("on", (l & Status.cassetteMotor) !== 0);
  lights.disc.classList.toggle("on", (l & Status.disc) !== 0);
  if (status?.tape && status.tape.duration > 0) {
    tapeProgress.max = status.tape.duration;
    tapeProgress.value = Math.min(status.tape.elapsed, status.tape.duration);
  } else {
    tapeProgress.value = 0;
  }
  if (!powered) return;
  stateText.textContent = paused ? "Paused" : !running ? "Stopped (hidden tab)" : describe();
}

function showStats(stats: Stats) {
  if (!statsList) return;
  const rows: [string, string][] = [
    ["Speed", `${(stats.speed * 100).toFixed(0)}%`],
    ["Frames drawn", `${stats.drawnPerSecond.toFixed(1)}/s`],
    ["Fields", `${stats.fieldsPerSecond.toFixed(1)}/s`],
    ["Batch (median)", `${stats.runMedian.toFixed(2)}ms`],
    ["Memory", `${(stats.memoryBytes / 1048576).toFixed(0)}MB`],
    ["Time dropped", `${(stats.droppedMs / 1000).toFixed(1)}s`],
    ["Sound", `${stats.audioPerSecond.toFixed(0)} samples/s`],
  ];
  statsList.replaceChildren(...rows.flatMap(([k, v]) => {
    const dt = document.createElement("dt");
    dt.textContent = k;
    const dd = document.createElement("dd");
    dd.textContent = v;
    return [dt, dd];
  }));
}

worker.onmessage = (event: MessageEvent<FromWorker>) => {
  const message = event.data;
  switch (message.type) {
    case "ready":
      ready = true;
      updateControls();
      // On straight away (silently: sound needs a click), as a real one would be.
      void powerOn();
      break;
    case "powered":
      if (message.generation !== generation) break;
      powered = true;
      stateText.textContent = describe();
      updateControls();
      break;
    case "restored":
      if (message.generation !== generation) break;
      plus1Box.checked = message.hardware.plus1;
      plus3Select.value = String(message.hardware.plus3);
      if (memorySelect) memorySelect.value = String(message.hardware.memory);
      updateControls();
      canvas.focus();
      break;
    case "status":
      lastStatus = message.machine;
      lastStats = message.stats;
      showStatus(message.machine, message.running);
      showStats(message.stats);
      break;
    case "frame":
      if (context2d && message.generation === generation) {
        context2d.putImageData(new ImageData(new Uint8ClampedArray(message.frame), 736, 576), 0, 0);
      }
      break;
    case "result":
      replies.get(message.id)?.(message);
      replies.delete(message.id);
      break;
    case "error":
      showError(message.fatal ? `The emulator stopped: ${message.message}. Reload the page to start again.` : message.message);
      if (message.fatal) {
        powered = false;
        ready = false;
        updateControls();
      }
      break;
  }
};
worker.onerror = (event) => showError(`The emulator didn't start: ${event.message}`);

updateControls();
send({ type: "fastTape", on: tapeFast.checked });
send({ type: "init", wasmUrl });

window.macelk = {
  screenText: async () => (await ask((id) => ({ type: "query", generation, id, what: "screenText" }))).text ?? "",
  status: () => lastStatus,
  powered: () => powered,
  audioPeak: () => audioPeak,
  stats: () => lastStats,
  open: openFile,
};
