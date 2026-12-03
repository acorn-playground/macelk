import ElkAgentKit
import ElkHost
import Foundation

/// The local socket `macelk-mcp --attach` talks to, so AI agents can drive
/// the Electron in the window in front. On unless turned off in Settings
/// (as MacBeeb's, which is always on). After MacBeeb's.
@MainActor
enum AgentServer {
    static let enabledKey = "MacElkAgentsEnabled"

    static var isEnabled: Bool {
        UserDefaults.standard.object(forKey: enabledKey) as? Bool ?? true
    }

    private static var server: AgentSocketServer?

    /// Serves agents, or stops, as the setting says.
    static func update() {
        if isEnabled {
            start()
        } else {
            stop()
        }
    }

    private static func start() {
        guard server == nil else { return }
        let tools = AgentTools(context: {
            // Tool calls arrive on the socket's threads, never the main one.
            DispatchQueue.main.sync {
                MainActor.assumeIsolated { MachineController.frontmost?.host.agentContext }
            }
        })
        let server = AgentSocketServer(tools: LoggedTools(tools: tools))
        server.onConnection = { connected in
            DispatchQueue.main.async {
                MainActor.assumeIsolated {
                    AgentLog.shared.add(connected ? .connected : .disconnected)
                    // The last agent's gone: don't leave machines held.
                    if !connected && AgentLog.shared.connections == 0 {
                        for controller in MachineController.all.values {
                            controller.host.setHeldForAgent(false)
                        }
                    }
                }
            }
        }
        do {
            try server.start()
            self.server = server
            AgentLog.shared.serverState = .serving
        } catch AgentSocketServer.StartError.inUse {
            AgentLog.shared.serverState = .inUse
        } catch {
            NSLog("MacElk: no agent socket: \(error)")
            AgentLog.shared.serverState = .failed(error.localizedDescription)
        }
    }

    private static func stop() {
        server?.stop()
        server = nil
        AgentLog.shared.serverState = .off
        for controller in MachineController.all.values {
            controller.host.setHeldForAgent(false)
        }
    }

    /// The MCP server, next to the app's executable (in the app bundle's
    /// Contents/MacOS; with `swift run`, in the build folder).
    static var serverURL: URL {
        (Bundle.main.executableURL ?? URL(fileURLWithPath: CommandLine.arguments[0]))
            .resolvingSymlinksInPath().deletingLastPathComponent().appendingPathComponent("macelk-mcp")
    }
}
