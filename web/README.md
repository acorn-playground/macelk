# MacElk in a browser

MacElk's Electron emulation, ElkCore, compiled to WebAssembly and run in a
page: sound, tapes (loaded fast while the motor runs), the Plus 1's
joysticks from gamepads, the Plus 3's discs, typing and save states. The
website's [play/macelk](https://acornplayground.org/play/macelk) page is
this front end with the site's markup.

```sh
scripts/build-wasm.sh   # ElkCore to .build-wasm/elk.wasm (from the repository's root)
cd web
npm install
npm test                # the module in Node, and the keyboard
npm run dev             # the page, at http://localhost:5173
npm run build           # dist/
```

`build-wasm.sh` needs swift.org's toolchain (Xcode's can't link
WebAssembly) and the Swift SDK for WebAssembly, e.g. with swiftly:

```sh
swiftly install 6.4.1
swift sdk install <the swift-6.4.1-RELEASE_wasm bundle's URL> --checksum <its checksum>
```

## How it fits together

- `Sources/ElkWasm` is a flat C ABI over ElkCore (`elk_create`,
  `elk_run`, `elk_insert_tape`...), and `Sources/ElkWasmModule` exports it
  as a WASI reactor. The native tests (`ElkWasmTests`) call the same
  functions.
- `src/elk-wasm.ts` wraps the ABI; `src/elk-worker.ts` runs the Electron in
  a worker, at 2MHz by the browser's clock, drawing to an OffscreenCanvas;
  `src/main.ts` is the page; `src/keys.ts` maps the host's keys to the
  Electron's matrix.
- The ROMs (`Sources/ElkROMs`) are bundled as assets: Acorn's and the
  expansions' makers' copyright, as in the app.

Save states are uncompressed here, so the Mac app's (compressed) ones won't
load in the page.
