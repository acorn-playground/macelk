import ElkAgentKit
import ElkCore
import ElkHost
import ElkROMs
import Foundation
import Testing

/// The agent tools, driving a headless Electron in-process (as macelk-mcp
/// does). After MacBeeb's AgentToolsTests.
struct AgentToolsTests {
    static func makeTools(plus3: Electron.DiscFilingSystem? = nil) -> (AgentTools, HeadlessSession) {
        let session = HeadlessSession(configuration: Electron.Configuration(roms: ElkROMs.all, plus3: plus3))
        session.machine.runUntilIdle()
        return (AgentTools(context: session), session)
    }

    static func text(_ result: ToolResult) -> String {
        result.content.compactMap { if case .text(let t) = $0 { t } else { nil } }.joined()
    }

    @Test func runCommandReturnsOutput() {
        let (tools, _) = Self.makeTools()
        let result = tools.call("run_command", arguments: ["text": "PRINT 6*7"])
        #expect(!result.isError)
        #expect(Self.text(result).contains("42"), "\(Self.text(result))")
    }

    @Test func typeTextThenReadScreen() {
        let (tools, _) = Self.makeTools()
        let typed = tools.call("type_text", arguments: ["text": "PRINT 6*7\n"])
        #expect(!typed.isError)
        let screen = Self.text(tools.call("read_screen_text", arguments: [:]))
        #expect(screen.contains("PRINT 6*7"), "\(screen)")
        #expect(screen.contains("42"), "\(screen)")
    }

    @Test func pressKeysTypesWithFunc() {
        let (tools, _) = Self.makeTools()
        // FUNC with P is the keyword PLOT.
        _ = tools.call("press_keys", arguments: ["keys": ["FUNC", "P"]])
        #expect(Self.text(tools.call("read_screen_text", arguments: [:])).contains(">PLOT"))
        #expect(tools.call("press_keys", arguments: ["keys": ["NOPE"]]).isError)
    }

    @Test func screenshotIsAPNG() throws {
        let (tools, _) = Self.makeTools()
        let shot = tools.call("screenshot", arguments: [:])
        guard case .png(let data) = try #require(shot.content.first) else {
            Issue.record("no image")
            return
        }
        #expect(data.starts(with: [0x89, 0x50, 0x4E, 0x47]))
        #expect(data.count > 1000)
    }

    @Test func peekPokeAndRunUntilAddress() {
        let (tools, session) = Self.makeTools()
        // &2000: INX : JMP &2000
        #expect(!tools.call("poke", arguments: ["address": "&2000", "bytes": [0xE8, 0x4C, 0x00, 0x20]]).isError)
        #expect(Self.text(tools.call("peek", arguments: ["address": "&2000", "length": 4])).contains("E8 4C 00 20"))
        #expect(tools.call("poke", arguments: ["address": "&C000", "bytes": [1]]).isError)
        _ = tools.call("type_text", arguments: ["text": "CALL &2000\n", "settle_seconds": 0])
        let result = Self.text(tools.call("run_until_address", arguments: ["address": "&2001"]))
        #expect(result.contains("reached &2001"), "\(result)")
        #expect(session.machine.instructionAddress == 0x2001)
        #expect(Self.text(tools.call("disassemble", arguments: ["address": "&2000", "count": 2])).contains("JMP"))
    }

    @Test func loadTape() {
        let (tools, _) = Self.makeTools()
        let path = testResources.appendingPathComponent("tapes/pugwash.uef").path
        let result = tools.call("load_tape", arguments: ["path": .string(path), "max_seconds": 40])
        #expect(!result.isError)
        #expect(Self.text(result).contains("pugwash.uef"))
        #expect(Self.text(tools.call("read_screen_text", arguments: [:])).contains("Pugwash Tune"))
        #expect(Self.text(tools.call("get_status", arguments: [:])).contains("tape:"))
    }

    @Test func listAndPlayGames() {
        let (tools, _) = Self.makeTools()
        let list = Self.text(tools.call("list_games", arguments: [:]))
        #expect(list.contains("elite: #1 Elite"))
        #expect(list.split(separator: "\n").count == 21)
        #expect(tools.call("play_game", arguments: ["id": "no-such-game"]).isError)
        // Snapper's short: its title screen waits for SPACE.
        let result = tools.call("play_game", arguments: ["id": "snapper"])
        #expect(!result.isError)
        #expect(Self.text(result).contains("Press SPACE BAR"), "\(Self.text(result))")
    }

    @Test func loadDiscFitsAPlus3() {
        let (tools, session) = Self.makeTools()
        let path = testResources.appendingPathComponent("discs/bcdtest.ssd").path
        let result = tools.call("load_disc", arguments: ["path": .string(path), "boot": false])
        #expect(!result.isError, "\(Self.text(result))")
        #expect(Self.text(result).contains("fitted a Plus 3"), "\(Self.text(result))")
        #expect(session.machine.configuration.plus3 == .adfsAndDFS)
        #expect(session.machine.drives.first?.disc != nil)
        let catalogue = Self.text(tools.call("run_command", arguments: ["text": "*DISC\n*CAT"]))
        #expect(catalogue.uppercased().contains("BCD"), "\(catalogue)")
    }

    @Test func setHardware() {
        let (tools, session) = Self.makeTools()
        let result = Self.text(tools.call("set_hardware", arguments: ["plus1": true, "memory": "turbo",
                                                                       "rombox": [["page": 4]]]))
        #expect(result.contains("plus1: fitted"), "\(result)")
        #expect(session.machine.plus1 != nil && session.machine.configuration.memory == .turbo)
        #expect(session.machine.configuration.romBox.first?.writable == true)
        #expect(Self.text(tools.call("get_hardware", arguments: [:])).contains("16K sideways RAM"))
        #expect(tools.call("set_hardware", arguments: ["memory": "lots"]).isError)
        // The machine still works.
        #expect(Self.text(tools.call("run_command", arguments: ["text": "PRINT 2+2"])).contains("4"))
    }

    @Test func snapshotAndRestore() {
        let (tools, _) = Self.makeTools()
        _ = tools.call("run_command", arguments: ["text": "A%=1"])
        _ = tools.call("save_snapshot", arguments: ["name": "before"])
        _ = tools.call("run_command", arguments: ["text": "A%=2"])
        #expect(!tools.call("restore_snapshot", arguments: ["name": "before"]).isError)
        let output = Self.text(tools.call("run_command", arguments: ["text": "PRINT A%"]))
        #expect(output.contains("         1"), "\(output)")
        // The new TV hasn't drawn a frame yet; the screenshot still works.
        #expect(!tools.call("screenshot", arguments: [:]).isError)
    }

    @Test func saveAndLoadState() throws {
        let (tools, _) = Self.makeTools()
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("macelk-agent-test.\(SaveStateFile.fileExtension)")
        _ = tools.call("run_command", arguments: ["text": "B%=77"])
        #expect(!tools.call("save_state", arguments: ["path": .string(url.path)]).isError)
        _ = tools.call("power_cycle", arguments: [:])
        #expect(!tools.call("load_state", arguments: ["path": .string(url.path)]).isError)
        #expect(Self.text(tools.call("run_command", arguments: ["text": "PRINT B%"])).contains("77"))
        try? FileManager.default.removeItem(at: url)
    }

    @Test func breakpointsAndStepping() {
        let (tools, _) = Self.makeTools()
        // &2000: LDA #5 : STA &70 : JSR &2010 : RTS / &2010: LDA &70 : CLC : ADC #1 : STA &71 : RTS
        _ = tools.call("poke", arguments: ["address": "&2000", "bytes": [0xA9, 5, 0x85, 0x70, 0x20, 0x10, 0x20, 0x60]])
        _ = tools.call("poke", arguments: ["address": "&2010", "bytes": [0xA5, 0x70, 0x18, 0x69, 1, 0x85, 0x71, 0x60]])
        let set = Self.text(tools.call("set_breakpoint", arguments: ["address": "&2010"]))
        #expect(set.hasPrefix("breakpoint 1: execute &2010"), "\(set)")

        // run_command waits for idle, so it reports the stop.
        let run = Self.text(tools.call("run_command", arguments: ["text": "CALL &2000"]))
        #expect(run.contains("stopped in the debugger: breakpoint 1"), "\(run)")

        let registers = Self.text(tools.call("registers", arguments: [:]))
        #expect(registers.contains("PC=&2010 A=&05"), "\(registers)")

        let step = Self.text(tools.call("step", arguments: ["kind": "instruction", "count": 3]))
        #expect(step.contains("> 2015  85 71"), "\(step)")
        #expect(step.contains("A=&06"), "\(step)")

        let out = Self.text(tools.call("step", arguments: ["kind": "out"]))
        #expect(out.contains("> 2007"), "\(out)")

        #expect(Self.text(tools.call("list_breakpoints", arguments: [:])).contains("hit 1 times"))
        _ = tools.call("delete_breakpoint", arguments: ["all": true])
        // A write watchpoint with a condition.
        _ = tools.call("set_breakpoint", arguments: ["address": "&71", "type": "write", "condition": "A == 6"])
        let typed = Self.text(tools.call("run_command", arguments: ["text": "CALL &2000"]))
        #expect(typed.contains("write &0071"), "\(typed)")
        _ = tools.call("delete_breakpoint", arguments: ["all": true])
        let resumed = Self.text(tools.call("continue", arguments: ["max_seconds": .number(0.5)]))
        #expect(resumed.contains("still running"), "\(resumed)")
        #expect(Self.text(tools.call("hardware_state", arguments: [:])).contains("ULA:"))
    }

    @Test func mcpProtocol() {
        let (tools, _) = Self.makeTools()
        let server = MCPServer(tools: tools, instructions: "test")
        let initialize = server.handle(["jsonrpc": "2.0", "id": 1, "method": "initialize",
                                        "params": ["protocolVersion": "2025-06-18"]])
        #expect(initialize?["result"]?["protocolVersion"]?.stringValue == "2025-06-18")
        #expect(initialize?["result"]?["serverInfo"]?["name"]?.stringValue == "macelk")
        #expect(server.handle(["jsonrpc": "2.0", "method": "notifications/initialized"]) == nil)
        let list = server.handle(["jsonrpc": "2.0", "id": 2, "method": "tools/list"])
        let names = list?["result"]?["tools"]?.arrayValue?.compactMap { $0["name"]?.stringValue } ?? []
        #expect(names.count > 30)
        #expect(names.contains("read_screen_text") && names.contains("set_breakpoint") && names.contains("set_hardware"))
        let call = server.handle(["jsonrpc": "2.0", "id": 3, "method": "tools/call",
                                  "params": ["name": "run_command", "arguments": ["text": "PRINT 6*7"]]])
        #expect(call?["result"]?["isError"]?.boolValue == false)
        #expect(call?["result"]?["content"]?.arrayValue?.first?["text"]?.stringValue?.contains("42") == true)
        let unknown = server.handle(["jsonrpc": "2.0", "id": 4, "method": "nope"])
        #expect(unknown?["error"]?["code"]?.intValue == -32601)
    }

    /// Newline-delimited JSON-RPC through a pipe, as an agent sends it.
    @Test func mcpOverAPipe() throws {
        let (tools, _) = Self.makeTools()
        let output = Pipe()
        let server = MCPServer(tools: tools, instructions: "test", output: output.fileHandleForWriting)
        let requests = [
            #"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}"#,
            #"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            #"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"type_text","arguments":{"text":"PRINT 6*7\n"}}}"#,
            "not json",
        ]
        var pending = requests[...]
        server.run { pending.popFirst() }
        try output.fileHandleForWriting.close()
        let lines = String(decoding: output.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self).split(separator: "\n")
        // The initialize result, the call's, and a parse error.
        #expect(lines.count == 3)
        let reply = try JSONDecoder().decode(JSONValue.self, from: Data(lines[1].utf8))
        let parseError = try JSONDecoder().decode(JSONValue.self, from: Data(lines[2].utf8))
        #expect(parseError["error"]?["code"]?.intValue == -32700)
        #expect(reply["id"]?.intValue == 2)
        #expect(reply["result"]?["content"]?.arrayValue?.first?["text"]?.stringValue?.contains("42") == true)
    }

    /// The app's socket: a server with the tools, and a connection to it
    /// (as macelk-mcp --attach makes).
    @Test func agentSocket() throws {
        let (tools, _) = Self.makeTools()
        let path = FileManager.default.temporaryDirectory.appendingPathComponent("macelk-test-\(getpid()).sock").path
        let server = AgentSocketServer(tools: tools, path: path)
        try server.start()
        defer { server.stop() }
        let connection = AppConnection(path: path)
        let result = connection.call("run_command", arguments: ["text": "PRINT 6*7"])
        #expect(!result.isError)
        #expect(Self.text(result).contains("42"))
        #expect(connection.call("no_such_tool", arguments: [:]).isError)
    }
}
