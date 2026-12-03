import ElkCore
import ElkHost
import Foundation
import Observation

/// The debugger window's view of one machine: snapshots fetched from the
/// emulation thread, and commands sent to it. (After MacBeeb's.)
@MainActor
@Observable
final class DebuggerModel {
    private let host: EmulatorHost
    /// The machine's controller, to take it off pause when the debugger
    /// runs it.
    @ObservationIgnored private weak var machine: MachineController?
    private(set) var snapshot: DebugSnapshot?
    /// The memory view's bytes as of the last stop, to show what changed.
    private(set) var previousMemory: [UInt8] = []
    var view = DebugView() {
        didSet { if view != oldValue { refresh() } }
    }
    /// The last error from a command, shown in the window.
    var message: String?
    /// True while the debugger window is on screen: snapshots are fetched
    /// only then.
    var isVisible = false {
        didSet {
            guard isVisible != oldValue else { return }
            if isVisible {
                refresh()
                // While running, a few times a second; a stop at once.
                timer = MainTimer.repeating(every: 0.1) { [weak self] in
                    guard let self else { return }
                    let state = self.host.debugStopState
                    if state.reason == nil {
                        self.ticks += 1
                        if self.ticks % 3 == 0 { self.refresh() }
                    } else if state.count != self.snapshot?.stopCount || self.snapshot?.stopReason == nil {
                        self.refresh()
                    }
                }
            } else {
                timer?.invalidate()
                timer = nil
            }
        }
    }
    @ObservationIgnored private var ticks = 0
    @ObservationIgnored private var refreshing = false
    @ObservationIgnored private var refreshAgain = false
    @ObservationIgnored private var timer: MainTimer?

    init(host: EmulatorHost, machine: MachineController) {
        self.host = host
        self.machine = machine
    }

    var isStopped: Bool { snapshot?.stopReason != nil }

    /// Fetches a new snapshot from the emulation thread.
    func refresh() {
        guard !refreshing else {
            refreshAgain = true
            return
        }
        refreshing = true
        let view = self.view
        Task {
            let result = try? await host.perform { machine in
                DebugSnapshot(machine: machine, view: view)
            }
            refreshing = false
            if let result {
                // At a new stop, remember the memory as it was before.
                if let old = snapshot, result.stopReason != nil, result.stopCount != old.stopCount,
                   old.view.memoryAddress == result.view.memoryAddress, old.memory.count == result.memory.count {
                    previousMemory = old.memory
                } else if result.view.memoryAddress != snapshot?.view.memoryAddress {
                    previousMemory = []
                }
                snapshot = result
            }
            if refreshAgain {
                refreshAgain = false
                refresh()
            }
        }
    }

    /// Runs `body` on the emulation thread, then refreshes.
    private func command(_ body: @escaping @Sendable (Electron) throws -> Void) {
        Task {
            do {
                try await host.perform { machine in try body(machine) }
                message = nil
            } catch {
                message = "\(error)"
            }
            refresh()
        }
    }

    // MARK: Running

    func pauseOrContinue() {
        if isStopped {
            run(.continue)
        } else {
            command { $0.debugger.pause() }
        }
    }

    /// Starts `runCommand`. A step usually finishes within a few cycles, so
    /// it's run on the spot (and the window shows where it went at once);
    /// anything longer carries on as the machine runs.
    func run(_ runCommand: RunCommand) {
        if machine?.paused == true {
            machine?.setPaused(false)
        }
        command { m in
            m.debugger.begin(runCommand)
            guard runCommand != .continue else { return }
            var cycles = 0
            while m.debugger.isRunningCommand && cycles < 40_000 {
                cycles += max(1, m.run(cycles: 2_000))
            }
        }
    }

    // MARK: Breakpoints

    func toggleBreakpoint(at address: UInt16) {
        command { $0.debugger.toggleBreakpoint(at: address) }
    }

    func addBreakpoint(_ breakpoint: Breakpoint) {
        command { try $0.debugger.add(breakpoint) }
    }

    func updateBreakpoint(_ breakpoint: Breakpoint) {
        command { try $0.debugger.update(breakpoint) }
    }

    func removeBreakpoint(id: Int) {
        command { $0.debugger.remove(id: id) }
    }

    func removeAllBreakpoints() {
        command { $0.debugger.removeAllBreakpoints() }
    }

    // MARK: State

    func setRegister(_ name: String, to value: Int) {
        command { try $0.setRegister(name, to: value) }
    }

    func write(_ value: UInt8, at address: UInt16) {
        command { m in
            guard address < 0x8000 else {
                throw DebuggerError("only RAM (&0000-&7FFF) can be changed")
            }
            m.poke(address, value)
        }
    }

    func setTracing(_ on: Bool) {
        command { $0.debugger.setTracing(capacity: on ? 10_000 : 0) }
    }

    /// A number, or else an expression evaluated now (e.g. "PC+3",
    /// "{&FFFE}", "OSWRCH").
    func address(_ text: String) async -> Int? {
        if let n = parseNumber(text) {
            return n
        }
        return try? await host.perform { machine in try machine.debugger.evaluate(text) }
    }
}

struct DebuggerError: Error, CustomStringConvertible {
    var description: String
    init(_ description: String) { self.description = description }
}

/// Parses &FF, $FF, 0xFF, %101 or decimal.
func parseNumber(_ text: String) -> Int? {
    let s = text.trimmingCharacters(in: .whitespaces)
    for prefix in ["&", "$", "0x", "0X"] where s.hasPrefix(prefix) {
        return Int(s.dropFirst(prefix.count), radix: 16)
    }
    if s.hasPrefix("%") { return Int(s.dropFirst(), radix: 2) }
    return Int(s)
}

/// `value` in upper case hex, at least `digits` long.
func hex(_ value: some BinaryInteger, _ digits: Int = 2) -> String {
    let text = String(value, radix: 16, uppercase: true)
    return String(repeating: "0", count: max(0, digits - text.count)) + text
}
