// elk: run a headless Acorn Electron from the command line.
//
//   elk [--seconds N] [--type TEXT] [--paste TEXT] [--screenshot FILE.png] [--text]
//       [--tape FILE.uef|.csw] [--disc FILE.adf|.ssd|.dsd] [--plus1] [--plus3 [adfs|dfs]]
//       [--cartridge FILE.rom] [--sound-expansion] [--memory turbo|mrb-turbo|mrb-shadow]
//       [--shift-break] [--pcs]
//
// Boots an Electron (OS 1.00, BASIC 2) with what's asked for fitted, types
// or pastes TEXT (\n for RETURN), runs for N seconds of emulated time after
// that (default 3), then writes a screenshot and/or prints the screen text.

import ElkCore
import ElkROMs
import Foundation
#if canImport(CoreGraphics)
import CoreGraphics
import ImageIO
import UniformTypeIdentifiers
#endif

func usage() -> Never {
    FileHandle.standardError.write(Data("usage: elk [--seconds N] [--type TEXT] [--screenshot FILE.png] [--text]\n".utf8))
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
