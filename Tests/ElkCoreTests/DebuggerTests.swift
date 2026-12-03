import Testing
@testable import ElkCore
import ElkROMs

extension Electron {
    /// Puts machine code at &0900 and types CALL &900, without waiting
    /// (so the debugger can stop in it).
    func startCall(_ code: [UInt8]) {
        load(code, at: 0x900)
        type("CALL &900\n")
    }
}

/// Two seconds of emulated time: plenty for BASIC to reach the code.
private let twoSeconds = 4_000_000

@Suite struct DebuggerTests {
    @Test func breakpointStopsBeforeTheInstruction() {
        let m = bootedElectron()
        m.startCall([0xA9, 0x41,            // &900 LDA #&41
                     0x85, 0x70,            // &902 STA &70
                     0x60])                 // &904 RTS
        m.poke(0x70, 0)
        let b = try! m.debugger.add(Breakpoint(start: 0x902))
        let reason = m.debugger.run(.continue, maxCycles: twoSeconds)
        #expect(reason == .breakpoint(id: b.id, address: 0x902, kind: .execute))
        #expect(m.isStoppedByDebugger)
        #expect(m.instructionAddress == 0x902)
        #expect(m.isAtInstruction)
        #expect(m.cpu.a == 0x41)
        #expect(m.peek(0x70) == 0, "stopped before the STA")
        #expect(m.debugger.breakpoints[0].hitCount == 1)

        // Held while stopped.
        let cycles = m.cycles
        #expect(m.run(cycles: 1000) == 0)
        #expect(m.cycles == cycles)

        // And on to the end.
        m.debugger.resume()
        #expect(m.runUntilIdle(maxSeconds: 5))
        #expect(m.peek(0x70) == 0x41)
    }

    @Test func stepOverRunsTheSubroutine() {
        let m = bootedElectron()
        var code: [UInt8] = [0x20, 0x10, 0x09,      // &900 JSR &910
                             0xA9, 0x01,            // &903 LDA #1
                             0x85, 0x71,            // &905 STA &71
                             0x60]                  // &907 RTS
        code += [UInt8](repeating: 0xEA, count: 0x10 - code.count)
        code += [0xA2, 0x05,                        // &910 LDX #5
                 0xCA,                              // &912 DEX
                 0xD0, 0xFD,                        // &913 BNE &912
                 0xA9, 0x55,                        // &915 LDA #&55
                 0x85, 0x70,                        // &917 STA &70
                 0x60]                              // &919 RTS
        m.poke(0x70, 0)
        m.startCall(code)
        try! m.debugger.add(Breakpoint(start: 0x900))
        #expect(m.debugger.run(.continue, maxCycles: twoSeconds) != nil)
        #expect(m.instructionAddress == 0x900)
        let stack = m.cpu.s

        #expect(m.debugger.run(.stepOver, maxCycles: 100_000) == .stepped)
        #expect(m.instructionAddress == 0x903)
        #expect(m.peek(0x70) == 0x55)
        #expect(m.cpu.x == 0)
        #expect(m.cpu.s == stack)

        #expect(m.debugger.run(.stepInto, maxCycles: 100) == .stepped)
        #expect(m.instructionAddress == 0x905)
        #expect(m.cpu.a == 1)

        // Not a JSR: stepping over is stepping in.
        #expect(m.debugger.run(.stepOver, maxCycles: 100) == .stepped)
        #expect(m.instructionAddress == 0x907)
        #expect(m.peek(0x71) == 1)
        m.debugger.resume()
        m.runUntilIdle(maxSeconds: 5)
    }

    @Test func stepIntoAndOut() {
        let m = bootedElectron()
        var code: [UInt8] = [0x20, 0x10, 0x09,      // &900 JSR &910
                             0x60]                  // &903 RTS
        code += [UInt8](repeating: 0xEA, count: 0x10 - code.count)
        code += [0xA9, 0x55,                        // &910 LDA #&55
                 0x48,                              // &912 PHA
                 0x68,                              // &913 PLA
                 0x85, 0x70,                        // &914 STA &70
                 0x60]                              // &916 RTS
        m.startCall(code)
        try! m.debugger.add(Breakpoint(start: 0x900))
        m.debugger.run(.continue, maxCycles: twoSeconds)
        #expect(m.debugger.run(.stepInto, maxCycles: 100) == .stepped)
        #expect(m.instructionAddress == 0x910)
        #expect(m.debugger.run(.stepInto, maxCycles: 100) == .stepped)
        #expect(m.instructionAddress == 0x912)
        // PHA and PLA don't count as returning.
        #expect(m.debugger.run(.stepOut, maxCycles: 100_000) == .stepped)
        #expect(m.instructionAddress == 0x903)
        #expect(m.peek(0x70) == 0x55)

        #expect(m.debugger.run(.runTo(0x903), maxCycles: 100) == nil, "already there: runs on")
        m.debugger.resume()
        m.runUntilIdle(maxSeconds: 5)
    }

    @Test func writeWatchpointStopsOnTheWrite() {
        let m = bootedElectron()
        m.poke(0x70, 0)
        m.startCall([0xA9, 0x41,            // &900 LDA #&41
                     0xA6, 0x71,            // &902 LDX &71
                     0x85, 0x70,            // &904 STA &70
                     0xE6, 0x70,            // &906 INC &70
                     0x60])                 // &908 RTS
        let w = try! m.debugger.add(Breakpoint(kind: .write, start: 0x70))
        #expect(m.debugger.run(.continue, maxCycles: twoSeconds) == .breakpoint(id: w.id, address: 0x70, kind: .write))
        // Mid-instruction, the write done.
        #expect(m.peek(0x70) == 0x41)
        #expect(!m.isAtInstruction)
        #expect(m.instructionAddress == 0x904)

        // INC writes twice (the old value, then the new): one stop.
        #expect(m.debugger.run(.continue, maxCycles: 100) == .breakpoint(id: w.id, address: 0x70, kind: .write))
        #expect(m.instructionAddress == 0x906)
        #expect(m.debugger.run(.stepInto, maxCycles: 100) == .stepped)
        #expect(m.instructionAddress == 0x908)
        #expect(m.peek(0x70) == 0x42)
        m.debugger.resume()
        m.runUntilIdle(maxSeconds: 5)

        // A read watchpoint.
        m.debugger.removeAllBreakpoints()
        let r = try! m.debugger.add(Breakpoint(kind: .read, start: 0x71))
        m.startCall([0xA9, 0x41, 0xA6, 0x71, 0x85, 0x70, 0xE6, 0x70, 0x60])
        #expect(m.debugger.run(.continue, maxCycles: twoSeconds) == .breakpoint(id: r.id, address: 0x71, kind: .read))
        #expect(m.instructionAddress == 0x902)
        m.debugger.resume()
        m.runUntilIdle(maxSeconds: 5)
    }

    @Test func conditionAndHitCount() throws {
        let m = bootedElectron()
        let code: [UInt8] = [0xA2, 0x00,            // &900 LDX #0
                             0xE8,                  // &902 INX
                             0x86, 0x70,            // &903 STX &70
                             0xE0, 0x0A,            // &905 CPX #10
                             0xD0, 0xF9,            // &907 BNE &902
                             0x60]                  // &909 RTS
        m.startCall(code)
        let b = try m.debugger.add(Breakpoint(start: 0x903, condition: "X == 7 && [&70] == 6"))
        #expect(m.debugger.run(.continue, maxCycles: twoSeconds) == .breakpoint(id: b.id, address: 0x903, kind: .execute))
        #expect(m.cpu.x == 7)
        #expect(m.debugger.breakpoints[0].hitCount == 1, "counted only when the condition holds")
        m.debugger.resume()
        m.runUntilIdle(maxSeconds: 5)

        // The third time.
        m.debugger.removeAllBreakpoints()
        try m.debugger.add(Breakpoint(start: 0x903, hitTarget: 3))
        m.startCall(code)
        m.debugger.run(.continue, maxCycles: twoSeconds)
        #expect(m.cpu.x == 3)
        m.debugger.resume()
        m.runUntilIdle(maxSeconds: 5)

        #expect(throws: DebugExpression.ParseError.self) {
            try m.debugger.add(Breakpoint(start: 0x903, condition: "X =="))
        }
        m.debugger.removeAllBreakpoints()
        #expect(!m.debugHooks, "nothing to watch: the hooks are off")
    }

    @Test func pagedROMBreakpoint() throws {
        let m = bootedElectron()
        let basicPage = m.ula.romPage
        #expect(m.romPageName(basicPage) == "BASIC")
        try m.debugger.add(Breakpoint(start: 0x8000, end: 0xBFFF, romPage: 3))
        m.type("PRINT 1\n")
        #expect(m.debugger.run(.continue, maxCycles: 1_000_000) == nil, "page 3 isn't selected")
        let b = try m.debugger.add(Breakpoint(start: 0x8000, end: 0xBFFF, romPage: basicPage))
        m.type("PRINT 2\n")
        guard case .breakpoint(let id, let address, _) = m.debugger.run(.continue, maxCycles: 1_000_000) else {
            Issue.record("didn't stop in BASIC")
            return
        }
        #expect(id == b.id)
        #expect((0x8000..<0xC000).contains(address))
    }

    @Test func pauseStopsAtAnInstruction() {
        let m = bootedElectron()
        m.run(cycles: 12_345)
        m.debugger.pause()
        #expect(m.debugger.stopReason == .requested)
        #expect(m.isAtInstruction)
        let snapshot = DebugSnapshot(machine: m, view: DebugView())
        #expect(snapshot.disassembly.contains { $0.isPC && $0.address == m.instructionAddress })
        #expect(snapshot.registers.first { $0.name == "PC" }?.value == Int(m.instructionAddress))
        #expect(snapshot.hardware.first?.name == "ULA")
    }

    @Test func traceRecordsInstructions() {
        let m = bootedElectron()
        m.debugger.setTracing(capacity: 10)
        m.startCall([0xA9, 0x41, 0x85, 0x70, 0x60])
        try! m.debugger.add(Breakpoint(start: 0x904))
        m.debugger.run(.continue, maxCycles: twoSeconds)
        let last = m.debugger.trace.last(3)
        #expect(last.map(\.pc) == [0x900, 0x902, 0x904])
        #expect(last[1].a == 0x41)
        #expect(last[1].bytes == [0x85, 0x70])
    }

    /// Going back in time replays the machine through breakpoints without
    /// stopping or counting them; running for real from there stops.
    @Test func rewindReplayDoesNotStop() throws {
        let m = bootedElectron()
        // Snapshots only when the machine's changed from outside (typing),
        // so seeking replays from before the CALL.
        m.enableRewind(seconds: 60, interval: 30)
        m.load([0xA9, 0x41, 0x85, 0x70, 0x60], at: 0x900)
        m.poke(0x70, 0)
        let before = m.cycles
        m.typeAndWait("CALL &900\n")
        let after = m.cycles
        #expect(m.peek(0x70) == 0x41)

        let b = try m.debugger.add(Breakpoint(start: 0x902))
        try m.rewinder!.seek(to: after)
        #expect(!m.isStoppedByDebugger)
        #expect(m.cycles == after)
        #expect(m.peek(0x70) == 0x41, "the replay ran the code")
        #expect(m.debugger.breakpoints[0].hitCount == 0)

        try m.rewinder!.seek(to: before)
        #expect(m.debugger.run(.continue, maxCycles: twoSeconds) == .breakpoint(id: b.id, address: 0x902, kind: .execute))
    }
}
