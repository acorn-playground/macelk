#!/usr/bin/env python3
"""Checks that ffi/include/elk.h declares what ffi/src defines: the same functions, with the same types in the same order."""
import pathlib, re, sys

root = pathlib.Path(__file__).resolve().parent.parent / "ffi"
header = re.sub(r"//.*", "", (root / "include/elk.h").read_text())
header = re.sub(r"_Nullable|const |#.*", "", header)
rust = "".join(re.sub(r"//.*", "", p.read_text()) for p in sorted((root / "src").glob("*.rs")) if p.name != "wasm.rs")

C = {"uint8_t": "u8", "uint16_t": "u16", "uint32_t": "u32", "uint64_t": "u64", "int32_t": "i32", "int64_t": "i64",
     "size_t": "usize", "double": "f64", "float": "f32", "bool": "bool", "void": "void", "elk_bytes": "Bytes",
     "elk_date": "Date", "elk_lights": "Lights", "elk_ula": "Ula", "elk_cpu": "Cpu", "elk_stop": "Stop",
     "elk_typing": "Typing", "elk_trace": "Trace", "elk_sd_card": "SDCardCallbacks", "elk_machine": "Electron",
     "elk_tv": "Tv", "elk_ring": "SampleRing", "elk_sounds": "DiscDriveSounds", "elk_recorder": "Recorder",
     "elk_disc": "Disc", "elk_volume": "DiscVolume", "elk_tape": "Tape", "elk_tape_position": "TapeState",
     "elk_tape_load": "TapeLoad", "elk_snapshot": "Snapshot", "elk_file": "SaveStateFile"}


def split(arguments):
    parts, depth, part = [], 0, ""
    for ch in arguments:
        depth += (ch in "(<") - (ch in ")" or ch == ">" and not part.endswith("-"))
        if ch == "," and depth == 0:
            parts.append(part)
            part = ""
        else:
            part += ch
    return [p.strip() for p in parts + [part] if p.strip()]


def c_type(text, named=True):
    if "(*" in text:
        return "function"
    stars = text.count("*")
    word = text.replace("*", " ").split()[0]
    return "*" * stars + C[word]


def rust_type(text):
    if 'extern "C" fn' in text:
        return "function"
    text = re.sub(r"Option<(.*)>$", r"\1", text)
    text = re.sub(r"\*(mut|const) |&mut |&", "*", text)
    return text.replace("c_void", "void")


declared = {}
for result, name, arguments in re.findall(r"^([\w ]+?\*?) ?(elk_\w+)\((.*?)\);", header, re.S | re.M):
    declared[name] = ([c_type(a) for a in split(arguments) if a != "void"], c_type(result + " x"))
defined = {}
for name, arguments, result in re.findall(r'extern "C" fn (elk_\w+)\((.*?)\)(?: -> ([^{]+?))? \{', rust, re.S):
    defined[name] = ([rust_type(a.split(":", 1)[1].strip()) for a in split(arguments)], rust_type(result or "void"))

bad = [f"{n}: header {declared.get(n)}, Rust {defined.get(n)}" for n in sorted(declared.keys() | defined.keys())
       if declared.get(n) != defined.get(n)]
print("\n".join(bad) or f"{len(defined)} functions agree")
sys.exit(bool(bad))
