// An Electron as the WebAssembly exports (Exports.swift) see it: ElkCore's
// Electron, its TV, and the ROMs it's built from, which the host supplies
// (ElkROMs isn't part of the WebAssembly build). After MacBeeb's BeebWasm.
//
// Nothing here emulates anything: it's bookkeeping between the flat ABI and
// the machine.

import ElkCore
#if os(WASI)
import FoundationEssentials
#else
import Foundation
#endif

final class WasmMachine {
    var configuration: Electron.Configuration
    private(set) var machine: Electron?
    let tv = TVOutput()

    /// Sound, when the host's asked for it: the samples the machine makes, at
    /// the host's rate, waiting for it to take them.
    private(set) var audio: (rate: Int, ring: SampleRing)?
    /// The joysticks as the host last set them (they stay plugged in
    /// through a power cycle).
    var joysticks: [(x: Double, y: Double, fire: Bool)] = [(0, 0, false), (0, 0, false)]

    /// The last frame as RGBA8, converted when it's asked for.
    let rgba: UnsafeMutablePointer<UInt32>
    private var rgbaFrame = -1

    init() {
        configuration = Electron.Configuration(roms: Electron.ROMSet(os: [], basic: []))
        rgba = .allocate(capacity: TVOutput.width * TVOutput.height)
        rgba.initialize(repeating: 0xFF00_0000, count: TVOutput.width * TVOutput.height)
    }

    deinit {
        rgba.deallocate()
    }

    /// Builds the machine afresh from the configuration (a power cycle),
    /// keeping the tape and the discs (as the app does).
    func powerOn() {
        let old = machine
        let new = Electron(configuration: configuration)
        if let old {
            for (index, drive) in old.drives.enumerated() where index < new.drives.count {
                new.drives[index].insert(drive.disc)
            }
            new.insertTape(old.tape)
        }
        install(new)
    }

    /// Replaces the machine with one restored from a save state.
    func restore(_ file: SaveStateFile) throws {
        let new = try file.makeMachine()
        configuration = file.configuration
        install(new)
    }

    private func install(_ new: Electron) {
        machine?.tv = nil
        machine?.detachAudio()
        new.tv = tv
        if let audio { new.attachAudio(sampleRate: audio.rate, ring: audio.ring) }
        for (index, stick) in joysticks.enumerated() {
            new.setJoystick(index, x: stick.x, y: stick.y, fire: stick.fire)
        }
        machine = new
    }

    /// Starts (or, with nil, stops) making sound at `rate` samples a second.
    func setAudio(rate: Int?) {
        machine?.detachAudio()
        guard let rate else {
            audio = nil
            return
        }
        // Two seconds' worth: the host takes them far more often.
        audio = (rate, SampleRing(capacity: rate * 2))
        machine?.attachAudio(sampleRate: rate, ring: audio!.ring)
    }

    /// The last complete frame, RGBA8 (bytes R, G, B, 255), top row first.
    func frameRGBA() -> UnsafeMutablePointer<UInt32> {
        if rgbaFrame != tv.frameCount {
            rgbaFrame = tv.frameCount
            tv.lastFrame.withUnsafeBufferPointer { frame in
                for i in frame.indices {
                    // 0x00RRGGBB to little-endian RGBA.
                    let v = frame[i]
                    rgba[i] = 0xFF00_0000 | (v & 0xFF) << 16 | (v & 0xFF00) | (v >> 16 & 0xFF)
                }
            }
        }
        return rgba
    }

    /// FNV-1a over the last frame's pixels (0x00RRGGBB): the same frame
    /// gives the same hash on every host.
    func frameHash() -> UInt32 {
        var hash: UInt32 = 0x811C_9DC5
        tv.lastFrame.withUnsafeBufferPointer { frame in
            for v in frame {
                for shift in stride(from: 0, to: 32, by: 8) {
                    hash = (hash ^ (v >> UInt32(shift) & 0xFF)) &* 0x0100_0193
                }
            }
        }
        return hash
    }
}
