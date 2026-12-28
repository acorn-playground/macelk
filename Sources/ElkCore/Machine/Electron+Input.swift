// The keyboard and joysticks, typing and pasting, waiting for the machine,
// and what's on its screen. (core/src/machine/input.rs has how.)

import CElk

extension Electron {
    // MARK: Keys

    public func isKeyDown(_ key: ElkKey) -> Bool {
        elk_machine_is_key_down(core, key.rawValue)
    }

    /// Presses or releases a key.
    public func setKey(_ key: ElkKey, down: Bool) {
        elk_machine_set_key(core, key.rawValue, down)
    }

    /// Lets every key go, and drops anything still to be typed.
    public func releaseAllKeys() {
        elk_machine_release_all_keys(core)
    }

    /// Types `text` on the keyboard, in emulated time, after anything
    /// already being typed.
    public func type(_ text: String) {
        give(text) { elk_machine_type(core, $0, $1) }
    }

    public var isTyping: Bool { elk_machine_is_typing(core) }

    /// Taps BREAK.
    public func pressBreak() {
        elk_machine_press_break(core)
    }

    /// Taps BREAK with another key held.
    public func breakHolding(_ key: ElkKey) {
        elk_machine_break_holding(core, key.rawValue)
    }

    public func shiftBreak() { breakHolding(.shift) }
    public func ctrlBreak() { breakHolding(.ctrl) }

    /// Gives `text` to the OS as it reads characters, much faster than
    /// typing.
    public func paste(_ text: String) {
        give(text) { elk_machine_paste(core, $0, $1) }
    }

    public var isPasting: Bool { elk_machine_is_pasting(core) }

    /// The keyboard's state, for diagnostics: BREAK, the keys held and the
    /// scheduled key events.
    public var inputDescription: String { takeText(elk_machine_input_description(core)) ?? "" }

    /// Sets a joystick's position (x and y from -1, left or down, to 1,
    /// right or up) and fire button: the Plus 1's joystick 0 or 1, and a
    /// digital interface's (joystick 0).
    public func setJoystick(_ index: Int, x: Double, y: Double, fire: Bool) {
        elk_machine_set_joystick(core, Int32(index), x, y, fire)
    }

    // MARK: Output

    /// What's on the screen, a line for each row of characters.
    public func screenText() -> [String] {
        (takeText(elk_machine_screen_text(core)) ?? "").split(separator: "\n", omittingEmptySubsequences: false).map(String.init)
    }

    /// Characters written through WRCHV, when capturing.
    public var capturedOutput: [UInt8] {
        get { take(elk_machine_captured_output(core)) ?? [] }
        set { elk_machine_set_captured_output(core, newValue, newValue.count) }
    }

    // MARK: Waiting

    /// Watches for the machine having nothing to do but wait for a key.
    public func watchForIdle(_ enabled: Bool) {
        elk_machine_watch_for_idle(core, enabled)
    }

    public var reachedIdle: Bool { elk_machine_reached_idle(core) }

    /// Watches for the CPU reaching `address` (nil stops watching).
    public func watch(address: UInt16?) {
        elk_machine_watch(core, address.map(Int32.init) ?? -1)
    }

    public var reachedWatchAddress: Bool { elk_machine_reached_watch_address(core) }

    /// Runs until the machine is waiting for a key, with nothing left to
    /// type or paste, then a little longer. Returns false if that didn't
    /// happen within `maxSeconds`.
    @discardableResult
    public func runUntilIdle(maxSeconds: Double = 60) -> Bool {
        defer { tellHost() }
        return elk_machine_run_until_idle(core, maxSeconds)
    }

    /// Runs until the CPU is about to execute the instruction at `address`.
    @discardableResult
    public func runUntil(address: UInt16, maxSeconds: Double) -> Bool {
        defer { tellHost() }
        return elk_machine_run_until_address(core, address, maxSeconds)
    }

    /// Runs until a tape's been loaded: until, once the motor's started,
    /// either it's been off for 20 seconds (loaders pause for less between
    /// files) or nothing's been read from the tape for 10 (a loader that
    /// waits for a key with the motor on), or the tape's run out, or
    /// `maxSeconds` of emulated
    /// time. `advance` runs the machine (a session may have its own way).
    /// Returns whether the motor started, and whether it finished in time.
    public func runUntilTapeLoaded(maxSeconds: Double, advance: ((Double) -> Void)? = nil) -> (started: Bool, finished: Bool) {
        let advance = advance ?? { self.run(seconds: $0) }
        let load = elk_tape_load_new(core), step = elk_tape_load_step()
        defer { elk_tape_load_free(load) }
        var elapsed = 0.0
        while elapsed < maxSeconds {
            advance(step)
            elapsed += step
            if elk_tape_load_check(load, core) { return (true, true) }
        }
        return (elk_tape_load_started(load), false)
    }

    // MARK: Loading programs

    /// Copies `bytes` into RAM at `address`.
    public func load(_ bytes: [UInt8], at address: UInt16) {
        elk_machine_load(core, bytes, bytes.count, address)
    }

    /// Installs a tokenised BASIC program at PAGE, as LOAD would.
    public func loadBASIC(_ program: [UInt8]) {
        elk_machine_load_basic(core, program, program.count)
    }
}
