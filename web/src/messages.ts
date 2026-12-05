// The messages between the page (main.ts) and the emulation worker
// (elk-worker.ts). Each machine the worker builds has a generation: input
// for an older one (sent before a power cycle) is dropped.

import type { DiscFormat, Memory, Plus3, Reset, TapeFormat } from "./elk-wasm.ts";

export type ROMName = "os" | "basic" | "plus1" | "adfs" | "dfs";

export interface Hardware {
  memory: Memory;
  plus1: boolean;
  plus3: Plus3;
}

export type ToWorker =
  | { type: "init"; wasmUrl: string }
  | { type: "canvas"; canvas: OffscreenCanvas | null }
  | { type: "power"; generation: number; roms: Partial<Record<ROMName, ArrayBuffer>>; hardware: Hardware }
  | { type: "configure"; generation: number; hardware: Hardware }
  | { type: "reset"; generation: number; kind: Reset }
  | { type: "key"; generation: number; code: number; down: boolean }
  | { type: "releaseKeys"; generation: number }
  | { type: "type"; generation: number; text: string }
  | { type: "insertTape"; generation: number; format: TapeFormat; bytes: ArrayBuffer }
  | { type: "ejectTape"; generation: number }
  | { type: "rewindTape"; generation: number }
  | { type: "fastTape"; on: boolean }
  | { type: "insertDisc"; generation: number; drive: 0 | 1; format: DiscFormat; bytes: ArrayBuffer }
  | { type: "ejectDisc"; generation: number; drive: 0 | 1 }
  | { type: "exportDisc"; generation: number; drive: 0 | 1; format: DiscFormat; id: number }
  | { type: "saveState"; generation: number; id: number }
  | { type: "restoreState"; generation: number; bytes: ArrayBuffer }
  | { type: "joystick"; index: 0 | 1; x: number; y: number; fire: boolean }
  | { type: "audio"; port: MessagePort; rate: number }
  | { type: "pause"; paused: boolean }
  | { type: "hidden"; hidden: boolean }
  | { type: "query"; generation: number; id: number; what: "screenText" };

export interface Stats {
  drawnPerSecond: number;
  fieldsPerSecond: number;
  speed: number;
  runMedian: number;
  memoryBytes: number;
  droppedMs: number;
  audioPerSecond: number;
}

export interface MachineStatus {
  generation: number;
  cycles: number;
  lights: number;
  tape: { elapsed: number; duration: number } | null;
}

export type FromWorker =
  | { type: "ready"; abi: number }
  | { type: "powered"; generation: number }
  | { type: "restored"; generation: number; hardware: Hardware }
  | { type: "status"; running: boolean; machine: MachineStatus | null; stats: Stats }
  | { type: "frame"; generation: number; frame: ArrayBuffer }
  | { type: "result"; id: number; bytes?: ArrayBuffer; text?: string; error?: string }
  | { type: "error"; message: string; fatal: boolean };
