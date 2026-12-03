// macelk-mcp: an MCP server that lets AI agents drive an Acorn Electron.
//
//   macelk-mcp                 run a headless Electron of its own
//       [--plus1] [--plus3 [adfs|dfs]] [--memory turbo|mrb-turbo|mrb-shadow]
//                              with those expansions fitted (set_hardware
//                              changes them later)
//   macelk-mcp --attach        drive the running MacElk app's machine (the
//                              window in front)
//
// Add to Claude Code with: claude mcp add macelk -- /path/to/macelk-mcp

import ElkAgentKit
import ElkCore
import ElkHost
import ElkROMs
import Foundation

func usage() -> Never {
    FileHandle.standardError.write(Data("""
    usage: macelk-mcp [--attach] [--plus1] [--plus3 [adfs|dfs]] [--memory turbo|mrb-turbo|mrb-shadow]
      Serves MCP over stdin and stdout. Add to Claude Code with:
        claude mcp add macelk -- \(CommandLine.arguments[0])

    """.utf8))
    exit(2)
}

var attach = false
var configuration = Electron.Configuration(roms: ElkROMs.all)
var arguments = CommandLine.arguments.dropFirst()
while let argument = arguments.popFirst() {
    switch argument {
    case "--attach":
        attach = true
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
    case "--memory":
        switch arguments.popFirst() {
        case "turbo": configuration.memory = .turbo
        case "mrb-turbo": configuration.memory = .masterRAMBoardTurbo
        case "mrb-shadow": configuration.memory = .masterRAMBoardShadow
        default: usage()
        }
    case "--help", "-h":
        usage()
    default:
        usage()
    }
}

let tools: ToolProvider
if attach {
    tools = AppConnection()
} else {
    let session = HeadlessSession(configuration: configuration)
    session.machine.runUntilIdle()
    tools = AgentTools(context: session)
}

MCPServer(tools: tools, instructions: mcpInstructions).run()
