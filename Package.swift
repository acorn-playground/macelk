// swift-tools-version: 6.2

import PackageDescription

// MacElk: an Acorn Electron emulator for the Mac, built the way MacBeeb is
// (and from much of MacBeeb's code: the 6502, the disc and tape formats,
// the TV, and the app around them).

let package = Package(
    name: "macelk",
    platforms: [.macOS(.v26)],
    products: [
        .library(name: "ElkCore", targets: ["ElkCore"]),
        .library(name: "ElkROMs", targets: ["ElkROMs"]),
        .library(name: "ElkLibrary", targets: ["ElkLibrary"]),
        .executable(name: "elk", targets: ["elk"]),
        .executable(name: "macelk-mcp", targets: ["macelk-mcp"]),
        .executable(name: "MacElk", targets: ["MacElk"]),
        .executable(name: "m6502-gen", targets: ["m6502-gen"]),
        .executable(name: "ElkWasmModule", targets: ["ElkWasmModule"]),
    ],
    dependencies: [
        // Software updates for the Mac app (as MacBeeb's).
        .package(url: "https://github.com/sparkle-project/Sparkle", from: "2.6.0"),
    ],
    targets: [
        // The emulation core: pure Swift, no UI or platform frameworks.
        //
        // Runtime exclusivity checks on class properties cost ~6x in the
        // per-cycle hot loop, so they're off for the core. (Compile-time
        // checks still apply.)
        .target(
            name: "ElkCore",
            swiftSettings: [.unsafeFlags(["-enforce-exclusivity=unchecked"])]
        ),

        // The ROM images: the Electron's OS and BASIC and the expansions'
        // (Acorn's and others' copyright, not GPL).
        .target(name: "ElkROMs", dependencies: ["ElkCore"], resources: [.copy("ROMs"), .copy("Sounds")]),

        // The Game Library: the Electron Top 20's catalogue, tapes and
        // covers (the games are their publishers' and authors' work, not
        // GPL), My Games, and quick saves.
        .target(name: "ElkLibrary", dependencies: ["ElkCore"], exclude: ["COVERS.md", "TAPES.md"],
                resources: [.copy("Covers"), .copy("Data"), .copy("Tapes")]),

        // Screenshots and video recording (AVFoundation).
        .target(name: "ElkCapture", dependencies: ["ElkCore"]),

        // Runs a machine on its own thread, paced by audio or the wall
        // clock; and the Mac's keyboard and game controllers as the
        // Electron's.
        .target(name: "ElkHost", dependencies: ["ElkCore", "ElkCapture", "ElkPrint"]),

        // Print jobs, and drawing them on paper (from MacBeeb's BeebPrint).
        .target(name: "ElkPrint"),

        // The Mac app: SwiftUI, AppKit and Metal.
        .executableTarget(
            name: "MacElk",
            dependencies: ["ElkCore", "ElkROMs", "ElkCapture", "ElkHost", "ElkPrint", "ElkAgentKit", "ElkLibrary",
                           .product(name: "Sparkle", package: "Sparkle")],
            // Sparkle.framework is embedded in Contents/Frameworks.
            linkerSettings: [.unsafeFlags(["-Xlinker", "-rpath", "-Xlinker", "@executable_path/../Frameworks"])]
        ),

        // Tools for AI agents, served over MCP (from MacBeeb's BeebAgentKit).
        .target(name: "ElkAgentKit", dependencies: ["ElkCore", "ElkROMs", "ElkCapture", "ElkHost", "ElkLibrary"]),
        // The MCP server: a headless Electron, or the app's (--attach).
        .executableTarget(name: "macelk-mcp", dependencies: ["ElkAgentKit", "ElkCore", "ElkROMs", "ElkHost"]),

        // WebAssembly: ElkCore behind a flat C ABI, and the module that
        // exports it, a WASI reactor (as MacBeeb's BeebWasm). scripts/
        // build-wasm.sh builds it with the Swift SDK for WebAssembly;
        // natively it's an ordinary library (which the tests call) and a
        // stub tool.
        .target(name: "ElkWasm", dependencies: ["ElkCore"]),
        .executableTarget(
            name: "ElkWasmModule",
            dependencies: ["ElkWasm"],
            linkerSettings: [.unsafeFlags(["-Xclang-linker", "-mexec-model=reactor"], .when(platforms: [.wasi]))]
        ),

        // Headless command-line Electron.
        .executableTarget(name: "elk", dependencies: ["ElkCore", "ElkROMs", "ElkLibrary"]),

        // 6502 state machine generator. Run `swift run m6502-gen` after
        // changing M6502GenKit; a test checks the output is up to date.
        .target(name: "M6502GenKit"),
        .executableTarget(name: "m6502-gen", dependencies: ["M6502GenKit"]),

        .testTarget(
            name: "ElkCoreTests",
            dependencies: ["ElkCore", "ElkROMs", "ElkHost", "ElkCapture", "M6502GenKit", "ElkAgentKit", "ElkLibrary",
                           "ElkWasm"],
            resources: [.copy("Resources")]
        ),
    ]
)
