import Foundation

/// A repeating timer on the main thread.
@MainActor
final class MainTimer {
    nonisolated(unsafe) private var timer: Timer?

    /// Calls `body` every `interval` seconds until invalidated.
    static func repeating(every interval: TimeInterval, _ body: @escaping @MainActor () -> Void) -> MainTimer {
        MainTimer(interval: interval, body)
    }

    private init(interval: TimeInterval, _ body: @escaping @MainActor () -> Void) {
        timer = Timer.scheduledTimer(withTimeInterval: interval, repeats: true) { _ in
            MainActor.assumeIsolated(body)
        }
    }

    func invalidate() {
        timer?.invalidate()
        timer = nil
    }

    deinit {
        timer?.invalidate()
    }
}
