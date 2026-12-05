// elk: run a headless Acorn Electron from the command line.
//
//   elk [--seconds N] [--type TEXT] [--paste TEXT] [--screenshot FILE.png] [--text]
//       [--tape FILE.uef|.csw] [--disc FILE.adf|.ssd|.dsd] [--plus1] [--plus3 [adfs|dfs]]
//       [--cartridge FILE.rom] [--sound-expansion] [--memory turbo|mrb-turbo|mrb-shadow]
//       [--shift-break] [--load [COMMAND]] [--game ID] [--list-games] [--pcs]
//
// Boots an Electron (OS 1.00, BASIC 2) with what's asked for fitted, types
// or pastes TEXT (\n for RETURN), runs for N seconds of emulated time after
// that (default 3), then writes a screenshot and/or prints the screen text.
//
// --load loads the tape: types CHAIN "" (or COMMAND, e.g. *RUN; after *TAPE
// if there's a Plus 3) and runs until it's loaded (the motor off for 20
// seconds, or nothing read from the tape for 10, as when a loader waits for
// a key), up to ten minutes of emulated time, then the N seconds.
//
// --game ID plays a game from the bundled Electron Top 20 (--list-games
// lists them): its tape, the hardware it needs, and --load with its
// command.

import ElkCore
import ElkLibrary
import ElkROMs
import Foundation
#if canImport(CoreGraphics)
import CoreGraphics
import ImageIO
import UniformTypeIdentifiers
#endif

func usage() -> Never {
    FileHandle.standardError.write(Data("""
        usage: elk [--seconds N] [--type TEXT] [--paste TEXT] [--screenshot FILE.png] [--text]
                   [--tape FILE.uef|.csw [--load [COMMAND]]] [--disc FILE.adf|.ssd|.dsd]
                   [--plus1] [--plus3 [adfs|dfs]] [--cartridge FILE.rom] [--sound-expansion]
                   [--memory turbo|mrb-turbo|mrb-shadow] [--shift-break] [--pcs]
                   [--game ID] [--list-games]

        """.utf8))
    exit(2)
}

func fail(_ message: String) -> Never {
    FileHandle.standardError.write(Data("elk: \(message)\n".utf8))
    exit(1)
}

var seconds = 3.0
var typeText: String?
var pasteText: String?
var screenshotPath: String?
var printText = false
var printPCs = false
var tapePath: String?
var discPath: String?
var shiftBreak = false
/// --load: the command that loads the tape.
var loadCommand: String?
var configuration = Electron.Configuration(roms: ElkROMs.all)

var arguments = CommandLine.arguments.dropFirst()
while let argument = arguments.popFirst() {
    switch argument {
    case "--seconds":
        guard let value = arguments.popFirst().flatMap(Double.init) else { usage() }
        seconds = value
    case "--type":
        guard let value = arguments.popFirst() else { usage() }
        typeText = value.replacingOccurrences(of: "\\n", with: "\n")
    case "--paste":
        guard let value = arguments.popFirst() else { usage() }
        pasteText = value.replacingOccurrences(of: "\\n", with: "\n")
    case "--screenshot":
        guard let value = arguments.popFirst() else { usage() }
        screenshotPath = value
    case "--text":
        printText = true
    case "--pcs":
        printPCs = true
    case "--tape":
        guard let value = arguments.popFirst() else { usage() }
        tapePath = value
    case "--disc":
        guard let value = arguments.popFirst() else { usage() }
        discPath = value
        if configuration.plus3 == nil { configuration.plus3 = .adfsAndDFS }
    case "--plus1":
        configuration.plus1 = true
    case "--plus3":
        if arguments.first == "adfs" {
            arguments.removeFirst()
            configuration.plus3 = .adfs
        } else {
            if arguments.first == "dfs" { arguments.removeFirst() }
            configuration.plus3 = .adfsAndDFS
        }
    case "--cartridge":
        guard let value = arguments.popFirst(), let data = FileManager.default.contents(atPath: value) else { usage() }
        configuration.plus1 = true
        let slot = configuration.cartridges[0] == nil ? 0 : 1
        configuration.cartridges[slot] = .rom(name: (value as NSString).lastPathComponent, lower: [UInt8](data), upper: nil)
    case "--sound-expansion":
        configuration.plus1 = true
        let slot = configuration.cartridges[0] == nil ? 0 : 1
        configuration.cartridges[slot] = .soundExpansion
    case "--memory":
        switch arguments.popFirst() {
        case "turbo": configuration.memory = .turbo
        case "mrb-turbo": configuration.memory = .masterRAMBoardTurbo
        case "mrb-shadow": configuration.memory = .masterRAMBoardShadow
        default: usage()
        }
    case "--shift-break":
        shiftBreak = true
    case "--list-games":
        for game in Catalogue.top20.games {
            print("\(game.id): #\(game.rank) \(game.title)\(game.publisher.map { " (\($0))" } ?? "")")
        }
        exit(0)
    case "--game":
        guard let id = arguments.popFirst() else { usage() }
        guard let game = Catalogue.top20.game(id: id.lowercased()) else { fail("no game \(id): --list-games lists them") }
        guard let url = ElkLibrary.tapeURL(for: game) else { fail("\(game.title)'s tape isn't included") }
        tapePath = url.path
        loadCommand = game.loadCommand
        configuration.memory = game.machine.memory
        if game.machine.plus1 { configuration.plus1 = true }
        if let plus3 = game.machine.plus3 { configuration.plus3 = plus3 }
        if let tip = game.tip { FileHandle.standardError.write(Data("\(game.title): \(tip)\n".utf8)) }
    case "--load":
        // An optional command: the next argument, unless it's an option.
        if let next = arguments.first, !next.hasPrefix("--") {
            arguments.removeFirst()
            loadCommand = next
        } else {
            loadCommand = "CHAIN \"\""
        }
    default:
        usage()
    }
}

let machine = Electron(configuration: configuration)
let tv = TVOutput()
machine.tv = tv

if let tapePath {
    guard let data = FileManager.default.contents(atPath: tapePath) else { fail("can't read \(tapePath)") }
    do {
        let bytes = [UInt8](data)
        machine.insertTape(tapePath.lowercased().hasSuffix(".csw") ? try CSW.tape(bytes) : try UEF.tape(bytes))
    } catch {
        fail("\(tapePath): \(error)")
    }
}
if let discPath {
    guard let data = FileManager.default.contents(atPath: discPath) else { fail("can't read \(discPath)") }
    do {
        machine.insertDisc(try Disc.fromImage([UInt8](data), named: discPath))
    } catch {
        fail("\(discPath): \(error)")
    }
}

// Let the OS start up.
machine.run(seconds: 2)
if shiftBreak {
    machine.shiftBreak()
    machine.run(seconds: 3)
}
if let typeText {
    machine.type(typeText)
    while machine.isTyping {
        machine.run(seconds: 0.1)
    }
}
if let pasteText {
    machine.paste(pasteText)
    while machine.isPasting {
        machine.run(seconds: 0.1)
    }
}

if let loadCommand {
    guard tapePath != nil else { fail("--load needs a --tape") }
    machine.type((configuration.plus3 != nil ? "*TAPE\n" : "") + loadCommand + "\n")
    while machine.isTyping {
        machine.run(seconds: 0.1)
    }
    let result = machine.runUntilTapeLoaded(maxSeconds: 600)
    if !result.started { fail("the tape didn't start: is \(loadCommand) the way it loads?") }
    if !result.finished { FileHandle.standardError.write(Data("elk: still loading after ten minutes\n".utf8)) }
}

if printPCs {
    // Where the CPU spends its time: a histogram of opcode fetches.
    var counts: [UInt16: Int] = [:]
    for _ in 0..<200_000 {
        machine.step()
        if machine.cpu.isAboutToExecute { counts[machine.cpu.abus, default: 0] += 1 }
    }
    for (pc, count) in counts.sorted(by: { $0.value > $1.value }).prefix(16) {
        print(String(format: "%04X %d", pc, count))
    }
}

machine.run(seconds: seconds)

if printText {
    for line in machine.screenText() {
        print(line)
    }
}

if let screenshotPath {
    #if canImport(CoreGraphics)
    var frame = tv.lastFrame
    let width = TVOutput.width, height = TVOutput.height
    let image = frame.withUnsafeMutableBytes { bytes -> CGImage? in
        guard let context = CGContext(data: bytes.baseAddress, width: width, height: height, bitsPerComponent: 8,
                                      bytesPerRow: width * 4, space: CGColorSpaceCreateDeviceRGB(),
                                      bitmapInfo: CGImageAlphaInfo.noneSkipFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue)
        else { return nil }
        return context.makeImage()
    }
    let url = URL(fileURLWithPath: screenshotPath)
    guard let image, let destination = CGImageDestinationCreateWithURL(url as CFURL, UTType.png.identifier as CFString, 1, nil)
    else { fail("can't write \(screenshotPath)") }
    CGImageDestinationAddImage(destination, image, nil)
    CGImageDestinationFinalize(destination)
    #else
    fail("screenshots need CoreGraphics")
    #endif
}
