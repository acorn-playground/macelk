import AppKit
import ElkCore
import ElkHost
import MetalKit
import SwiftUI

/// The Electron's screen. Takes keyboard focus and sends keys to the
/// machine. (After MacBeeb's.)
final class EmulatorNSView: MTKView {
    var host: EmulatorHost?
    /// The controls ID of what's in the machine, whose own keys win (see
    /// `KeyboardSettings`).
    var keyboardGame: () -> String? = { nil }
    var renderer: Renderer?
    /// Called when the window becomes key.
    var onBecomeKey: () -> Void = {}
    /// Called when its window closes.
    var onClose: () -> Void = {}

    // MARK: Zoom

    /// Posted (with the host, and the zoom in userInfo) by View > Zoom.
    static let setZoom = Notification.Name("MacElkSetZoom")
    /// Forgets the keys held on the Mac: the machine's been replaced (a
    /// loaded state), so they've been released on the Electron.
    static let resetKeys = Notification.Name("MacElkResetKeys")
    /// Brings the host's window to the front (the Game Library's played a
    /// game in it).
    static let bringToFront = Notification.Name("MacElkBringToFront")
    /// The picture's height at 100%: the default window's.
    static let actualHeight: CGFloat = 720
    /// Called with the zoom the picture's at when the view's resized.
    var onZoom: (Double) -> Void = { _ in }

    private var pictureSize: CGSize {
        let height = min(bounds.height, bounds.width / Renderer.aspect)
        return CGSize(width: height * Renderer.aspect, height: height)
    }

    override func setFrameSize(_ newSize: NSSize) {
        super.setFrameSize(newSize)
        let zoom = pictureSize.height / Self.actualHeight
        DispatchQueue.main.async { [weak self] in self?.onZoom(zoom) }
    }

    /// Resizes the window so the picture is `zoom` times its actual size,
    /// keeping the window's top left where it is (and on the screen).
    @objc private func applyZoom(_ notification: Notification) {
        guard (notification.object as AnyObject?) === host, let zoom = notification.userInfo?["zoom"] as? Double,
              let window else { return }
        let content = window.contentLayoutRect.size
        var frame = window.frame
        var height = Self.actualHeight * zoom
        if let screen = window.screen?.visibleFrame {
            height = min(height, screen.height - (frame.height - content.height),
                         (screen.width - (frame.width - content.width)) / Renderer.aspect)
        }
        let target = CGSize(width: (height * Renderer.aspect).rounded(), height: height.rounded())
        let size = CGSize(width: frame.width + target.width - content.width,
                          height: frame.height + target.height - content.height)
        frame.origin.y += frame.height - size.height
        frame.size = size
        if let screen = window.screen?.visibleFrame {
            frame.origin.x = max(screen.minX, min(frame.origin.x, screen.maxX - frame.width))
            frame.origin.y = max(screen.minY, min(frame.origin.y, screen.maxY - frame.height))
        }
        window.setFrame(frame, display: true, animate: true)
    }

    @objc private func bringToFront(_ notification: Notification) {
        guard (notification.object as AnyObject?) === host else { return }
        window?.makeKeyAndOrderFront(nil)
    }

    @objc private func resetKeys(_ notification: Notification) {
        guard (notification.object as AnyObject?) === host else { return }
        translator.reset()
    }

    // MARK: Focus

    override var acceptsFirstResponder: Bool { true }

    override func resignFirstResponder() -> Bool {
        // Keys held down here mustn't stay down on the Electron.
        translator.reset()
        host?.send(.releaseAllKeys)
        return super.resignFirstResponder()
    }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        window?.makeFirstResponder(self)
        updateTranslator()
        let center = NotificationCenter.default
        center.addObserver(self, selector: #selector(windowDidResignKey), name: NSWindow.didResignKeyNotification, object: window)
        center.addObserver(self, selector: #selector(windowDidBecomeKey), name: NSWindow.didBecomeKeyNotification, object: window)
        center.addObserver(self, selector: #selector(windowWillClose), name: NSWindow.willCloseNotification, object: window)
        center.addObserver(self, selector: #selector(applyZoom), name: Self.setZoom, object: nil)
        center.addObserver(self, selector: #selector(resetKeys), name: Self.resetKeys, object: nil)
        center.addObserver(self, selector: #selector(bringToFront), name: Self.bringToFront, object: nil)
        if window?.isKeyWindow == true {
            onBecomeKey()
        }
    }

    @objc private func windowDidBecomeKey(_ notification: Notification) {
        onBecomeKey()
    }

    @objc private func windowWillClose(_ notification: Notification) {
        onClose()
    }

    @objc private func windowDidResignKey(_ notification: Notification) {
        translator.reset()
        host?.send(.releaseAllKeys)
    }

    // MARK: Keys

    /// Rebuilt when the settings change (see `updateTranslator`).
    private var translator = KeyboardSettings.shared.translator()

    /// Picks up keyboard settings changes, and a change of game; keys held
    /// across a change still release properly.
    func updateTranslator() {
        let settings = KeyboardSettings.shared
        withObservationTracking {
            let fresh = settings.translator(game: keyboardGame())
            translator.mode = fresh.mode
            translator.customKeys = fresh.customKeys
        } onChange: { [weak self] in
            DispatchQueue.main.async { self?.updateTranslator() }
        }
    }

    /// While a pause (a function key's FUNC, held before its digit) is
    /// running, key actions wait until then, in order.
    private var pausedUntil = DispatchTime.now()

    private func perform(_ actions: [KeyboardTranslator.Action]) {
        for action in actions {
            switch action {
            case .key(let key, let down):
                if pausedUntil > .now() {
                    let host = self.host
                    DispatchQueue.main.asyncAfter(deadline: pausedUntil) {
                        host?.send(.key(key, down: down))
                    }
                } else {
                    host?.send(.key(key, down: down))
                }
            case .pause(let seconds):
                pausedUntil = max(pausedUntil, .now()) + seconds
            case .tapCapsLock:
                host?.send(.key(.capsLockFunc, down: true))
                let host = self.host
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.06) {
                    host?.send(.key(.capsLockFunc, down: false))
                }
            }
        }
    }

    override func keyDown(with event: NSEvent) {
        // Command combinations belong to the menus.
        if event.modifierFlags.contains(.command) {
            super.keyDown(with: event)
            return
        }
        perform(translator.keyDown(keyCode: event.keyCode, characters: event.characters,
                                   modifiers: .init(event.modifierFlags), isRepeat: event.isARepeat))
    }

    override func keyUp(with event: NSEvent) {
        perform(translator.keyUp(keyCode: event.keyCode))
    }

    override func flagsChanged(with event: NSEvent) {
        perform(translator.flagsChanged(keyCode: event.keyCode, modifiers: .init(event.modifierFlags)))
    }
}

extension KeyboardTranslator.Modifiers {
    init(_ flags: NSEvent.ModifierFlags) {
        self = []
        if flags.contains(.shift) { insert(.shift) }
        if flags.contains(.control) { insert(.control) }
        if flags.contains(.option) { insert(.option) }
        if flags.contains(.command) { insert(.command) }
        if flags.contains(.capsLock) { insert(.capsLock) }
    }
}

struct EmulatorView: NSViewRepresentable {
    let host: EmulatorHost
    let style: DisplayStyle
    let monitor: Monitor
    var onZoom: (Double) -> Void = { _ in }
    var keyboardGame: () -> String? = { nil }
    var onBecomeKey: () -> Void = {}
    var onClose: () -> Void = {}

    func makeNSView(context: Context) -> EmulatorNSView {
        let device = MTLCreateSystemDefaultDevice()
        let view = EmulatorNSView(frame: .zero, device: device)
        view.host = host
        view.onZoom = onZoom
        view.onBecomeKey = onBecomeKey
        view.onClose = onClose
        view.keyboardGame = keyboardGame
        view.colorPixelFormat = .bgra8Unorm
        view.clearColor = MTLClearColor(red: 0, green: 0, blue: 0, alpha: 1)
        view.preferredFramesPerSecond = 120
        if let device {
            view.renderer = Renderer(device: device, pixelFormat: view.colorPixelFormat, host: host)
        }
        view.delegate = view.renderer
        view.renderer?.style = style
        view.renderer?.monitor = monitor
        return view
    }

    func updateNSView(_ view: EmulatorNSView, context: Context) {
        view.renderer?.style = style
        view.renderer?.monitor = monitor
    }
}
