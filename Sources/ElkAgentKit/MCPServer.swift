import Foundation

/// Something that runs agent tools: `AgentTools` in-process, or a
/// connection to the app.
public protocol ToolProvider: Sendable {
    func call(_ name: String, arguments: JSONValue) -> ToolResult
}

extension AgentTools: ToolProvider {}

/// A Model Context Protocol server over stdio: newline-delimited JSON-RPC
/// 2.0, serving the agent tools.
public final class MCPServer {
    let tools: ToolProvider
    let instructions: String
    let output: FileHandle

    public init(tools: ToolProvider, instructions: String, output: FileHandle = .standardOutput) {
        self.tools = tools
        self.instructions = instructions
        self.output = output
    }

    /// Serves requests from stdin until it closes.
    public func run() {
        run { readLine(strippingNewline: true) }
    }

    /// Serves requests, a line each, until `nextLine` returns nil.
    public func run(nextLine: () -> String?) {
        while let line = nextLine() {
            guard !line.isEmpty else { continue }
            guard let data = line.data(using: .utf8),
                  let message = try? JSONDecoder().decode(JSONValue.self, from: data) else {
                send(["jsonrpc": "2.0", "id": .null, "error": ["code": -32700, "message": "parse error"]])
                continue
            }
            if let response = handle(message) {
                send(response)
            }
        }
    }

    /// Handles one message; returns the response, or nil for notifications.
    public func handle(_ message: JSONValue) -> JSONValue? {
        let id = message["id"]
        let method = message["method"]?.stringValue ?? ""
        let params = message["params"] ?? [:]

        func result(_ value: JSONValue) -> JSONValue? {
            guard let id else { return nil }
            return ["jsonrpc": "2.0", "id": id, "result": value]
        }

        switch method {
        case "initialize":
            let version = params["protocolVersion"]?.stringValue ?? "2025-06-18"
            return result([
                "protocolVersion": .string(version),
                "capabilities": ["tools": ["listChanged": false]],
                "serverInfo": ["name": "macelk", "version": "0.1"],
                "instructions": .string(instructions),
            ])
        case "ping":
            return result([:])
        case "tools/list":
            let list = AgentTools.definitions.map { tool -> JSONValue in
                ["name": .string(tool.name), "description": .string(tool.description), "inputSchema": tool.inputSchema]
            }
            return result(["tools": .array(list)])
        case "tools/call":
            guard let name = params["name"]?.stringValue else {
                return error(id, -32602, "missing tool name")
            }
            let outcome = tools.call(name, arguments: params["arguments"] ?? [:])
            return result(outcome.json)
        default:
            if method.hasPrefix("notifications/") {
                return nil
            }
            return error(id, -32601, "method not found: \(method)")
        }
    }

    private func error(_ id: JSONValue?, _ code: Int, _ text: String) -> JSONValue? {
        guard let id else { return nil }
        return ["jsonrpc": "2.0", "id": id, "error": ["code": .number(Double(code)), "message": .string(text)]]
    }

    private func send(_ message: JSONValue) {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.withoutEscapingSlashes]
        guard var data = try? encoder.encode(message) else { return }
        data.append(0x0A)
        output.write(data)
    }
}

extension ToolResult {
    /// MCP's CallToolResult form.
    public var json: JSONValue {
        let items = content.map { item -> JSONValue in
            switch item {
            case .text(let text):
                return ["type": "text", "text": .string(text)]
            case .png(let data):
                return ["type": "image", "data": .string(data.base64EncodedString()), "mimeType": "image/png"]
            }
        }
        return ["content": .array(items), "isError": .bool(isError)]
    }

    public init(json: JSONValue) {
        let items = json["content"]?.arrayValue ?? []
        content = items.compactMap { item in
            switch item["type"]?.stringValue {
            case "text": return item["text"]?.stringValue.map { .text($0) }
            case "image": return item["data"]?.stringValue.flatMap { Data(base64Encoded: $0) }.map { .png($0) }
            default: return nil
            }
        }
        isError = json["isError"]?.boolValue ?? false
    }
}

/// What agents are told about the machine when they connect.
public let mcpInstructions = """
This server drives an emulated Acorn Electron: a 6502 at 2MHz (1MHz when it shares RAM with the screen), OS 1.00 and BBC BASIC 2, \
optionally with a Plus 1 (two cartridge slots, joysticks, a printer port), a Plus 3 (a 3.5" disc drive with ADFS, and ACP's 1770 DFS for DFS discs), \
a memory upgrade (Turbo board or Slogger's Master RAM Board) and a ROMBox. get_hardware says what's fitted; set_hardware changes it (and power cycles). \
Time is emulated time: waits are exact and run much faster than real time.

Typical use: run_command for BASIC lines and * commands (fast, returns the OS's output and the screen); \
load_tape with a .uef or .csw path to load a tape (CHAIN ""; tapes load at real speed in emulated time); \
load_disc with an .adf/.adl (ADFS) or .ssd/.dsd (DFS) path, which fits a Plus 3 if needed and boots it; \
type_text or press_keys for programs that read the keyboard directly; read_screen_text to see what's on screen (any mode); \
screenshot for graphics; run / run_until_idle to let time pass; peek, poke and disassemble for memory and code.

The Electron's keyboard: there are no function keys. FUNC with 1-0 gives the BBC's f1-f10 (press_keys ["FUNC","1"]), \
FUNC with a letter types a BASIC keyword, CTRL and SHIFT as usual, COPY, DELETE, ESCAPE, RETURN, the four arrow keys, \
and BREAK (press_break, with shift to boot a disc or ctrl for a hard reset). CAPS LK is SHIFT with FUNC; the Electron starts in capitals.

Debugging: set_breakpoint (execute, or read/write watchpoints, with conditions), then continue; step (instruction, over, out, to); \
registers and set_register; trace for the last N instructions; hardware_state for the ULA, memory and expansions. \
Addresses can be expressions such as "{&FFFE}", "PC+3" or OS entry points such as OSWRCH. \
When the debugger stops the machine it stays stopped (other tools say so) until continue or step, \
or a tool that runs the machine carries on from the stop; pass resume: false to leave it stopped. \
Breakpoints survive restore_snapshot, load_state and power_cycle. \
In the app, the machine runs in real time between tool calls; set_real_time on: false holds it still, so replays are exact. \
History: rewind goes back up to about a minute.

The machine starts at the BASIC prompt ("BASIC" then ">"). In BASIC, lines with numbers are stored (then RUN); lines without run immediately. \
Mode 6 is the default screen mode (40x25 text).
"""
