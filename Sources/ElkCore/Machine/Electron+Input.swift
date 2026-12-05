// Typing, pasting, and watching for the machine to wait for input.
//
// After MacBeeb's BBCMicro+Input.swift.

extension Electron {
    struct KeyEvent: Codable {
        var cycle: UInt64
        var key: ElkKey
        var down: Bool
    }

    /// How long typed keys are held, and the gap after release. The OS
    /// scans the keyboard every 10ms, so this is comfortably long.
    static let typingKeyDownCycles: UInt64 = 2_000_000 * 40 / 1000
    static let typingKeyUpCycles: UInt64 = 2_000_000 * 40 / 1000

    public func isKeyDown(_ key: ElkKey) -> Bool {
        if key == .breakKey { return breakHeld }
        guard key.isInMatrix else { return false }
        return keyColumns[key.column] & UInt8(1 << key.bit) != 0
    }

    /// Presses or releases a key now.
    public func setKey(_ key: ElkKey, down: Bool) {
        rewinder?.record(.key(key, down: down))
        applyKey(key, down: down)
    }

    func applyKey(_ key: ElkKey, down: Bool) {
        if key == .breakKey {
            // The CPU is held in reset while BREAK is down, and starts
            // when it's released.
            if breakHeld && !down {
                reset()
            }
            breakHeld = down
            return
        }
        guard key.isInMatrix else { return }
        if down {
            keyColumns[key.column] |= UInt8(1 << key.bit)
        } else {
            keyColumns[key.column] &= ~UInt8(1 << key.bit)
        }
    }

    /// Types `text` through the keyboard matrix, one key at a time, starting
    /// after anything already being typed. Characters that can't be typed
    /// are skipped. "\n" and "\r" press RETURN.
    public func type(_ text: String) {
        rewinder?.keyframe()
        var time = max(cycles, keyEvents.last.map { $0.cycle + Self.typingKeyUpCycles } ?? cycles)
        // With caps lock on (as the Electron starts), SHIFT gives lower case.
        let capsLock = ula.capsLockLight
        for character in text {
            guard var typing = ElkKey.forCharacter(character) else { continue }
            if capsLock && character.isLetter && character.isASCII {
                typing.shift.toggle()
            }
            let modifier: ElkKey? = typing.shift ? .shift : typing.ctrl ? .ctrl : nil
            if let modifier {
                keyEvents.append(KeyEvent(cycle: time, key: modifier, down: true))
            }
            keyEvents.append(KeyEvent(cycle: time, key: typing.key, down: true))
            time += Self.typingKeyDownCycles
            keyEvents.append(KeyEvent(cycle: time, key: typing.key, down: false))
            if let modifier {
                keyEvents.append(KeyEvent(cycle: time, key: modifier, down: false))
            }
            time += Self.typingKeyUpCycles
        }
    }

    /// Presses and releases BREAK.
    public func pressBreak() {
        rewinder?.keyframe()
        applyKey(.breakKey, down: true)
        schedule(KeyEvent(cycle: cycles + 200_000, key: .breakKey, down: false))
    }

    /// BREAK with a key held (released a second later): SHIFT boots the
    /// disc or cartridge, CTRL resets as at power on, and filing systems
    /// take letters (A for ADFS, D for DFS, T for the tape).
    public func breakHolding(_ key: ElkKey) {
        rewinder?.keyframe()
        applyKey(key, down: true)
        applyKey(.breakKey, down: true)
        schedule(KeyEvent(cycle: cycles + 200_000, key: .breakKey, down: false))
        schedule(KeyEvent(cycle: cycles + 2_000_000, key: key, down: false))
    }

    public func shiftBreak() { breakHolding(.shift) }
    public func ctrlBreak() { breakHolding(.ctrl) }

    func schedule(_ event: KeyEvent) {
        let index = keyEvents.firstIndex { $0.cycle > event.cycle } ?? keyEvents.endIndex
        keyEvents.insert(event, at: index)
    }

    /// True while typed text is still being entered.
    public var isTyping: Bool { !keyEvents.isEmpty }

    /// Applies key events that are due.
    func processKeyEvents() {
        while let event = keyEvents.first, event.cycle <= cycles {
            keyEvents.removeFirst()
            applyKey(event.key, down: event.down)
        }
    }

    /// Releases every key (e.g. when the window loses focus).
    public func releaseAllKeys() {
        rewinder?.record(.releaseAllKeys)
        applyReleaseAllKeys()
    }

    func applyReleaseAllKeys() {
        for column in 0..<14 {
            keyColumns[column] = 0
        }
        if breakHeld {
            applyKey(.breakKey, down: false)
        }
    }

    // MARK: Paste

    /// OS entry point.
    static let osrdch: UInt16 = 0xFFE0

    struct Paste: Codable {
        var text: [UInt8]
        var index = 0
        /// Waiting for OSRDCH to be called: a key is held to wake it.
        var waiting = true
    }

    /// Enters text as if typed, but fast: each call to OSRDCH returns the
    /// next character. (b2's method, as MacBeeb does it: a key is pressed
    /// to wake the OS, then erased with DELETE.) "\n" is RETURN.
    public func paste(_ text: String) {
        let bytes = text.unicodeScalars.compactMap { scalar -> UInt8? in
            scalar == "\n" ? 13 : scalar.isASCII ? UInt8(scalar.value) : nil
        }
        guard !bytes.isEmpty else { return }
        rewinder?.keyframe()
        paste = Paste(text: bytes)
        applyKey(.space, down: true)
        updateOpcodeHooks()
    }

    public var isPasting: Bool { paste != nil }

    func updateOpcodeHooks() {
        opcodeHooks = paste != nil || watchForIdle || captureOutput || watchAddress != nil
    }

    /// The vector at `address` (in page 2).
    func vector(_ address: Int) -> UInt16 {
        UInt16(peek(UInt16(address + 1))) << 8 | UInt16(peek(UInt16(address)))
    }

    /// Called at each opcode fetch while `opcodeHooks` is set, with the
    /// opcode on the data bus.
    func opcodeFetched() {
        let address = cpu.abus
        if address == watchAddress {
            reachedWatchAddress = true
            stopRequested = true
        }
        if watchForIdle {
            // Looking in the keyboard buffer (REMV and CNPV, buffer 0).
            if cpu.x == 0 && (address == vector(0x22C) || address == vector(0x22E)) {
                keyboardPolled()
            }
        }
        // Capture at WRCHV's target: OSASCI and OSNEWL jump there directly.
        if captureOutput && address == vector(0x20E) {
            capturedOutput.append(cpu.a)
        }
        if address == Self.osrdch, var paste {
            if paste.waiting {
                applyKey(.space, down: false)
                paste.waiting = false
                cpu.a = 127
            } else {
                cpu.a = paste.text[paste.index]
                paste.index += 1
            }
            self.paste = paste.index == paste.text.count ? nil : paste
            // No Escape, and pretend the instruction was RTS.
            cpu.c = false
            cpu.dbus = 0x60
            updateOpcodeHooks()
        }
    }

    // MARK: Idle

    /// How long the machine must be waiting for input to count as idle:
    /// half a second.
    static let waitingCycles: UInt64 = 1_000_000
    /// The longest gap between keyboard polls that's still polling.
    static let keyboardPollGap: UInt64 = 200_000

    /// Watches for the machine waiting for input, with nothing left to type
    /// or paste: when it happens `reachedIdle` is set and `run` stops.
    ///
    /// Waiting is seen by what the machine does: polling the OS's keyboard
    /// buffer (not the matrix, which the OS scans from its interrupt
    /// whatever is running) with nothing
    /// else happening (the picture unchanged, no cassette or disc motor
    /// running) for half a second.
    public func watchForIdle(_ enabled: Bool) {
        watchForIdle = enabled
        reachedIdle = false
        lastActivity = cycles
        pollingSince = cycles
        lastKeyboardPoll = cycles &- Self.keyboardPollGap &- 1
        screenHash = 0
        lastScreenHash = 0
        previousScreenHash = 0
        updateOpcodeHooks()
    }

    func keyboardPolled() {
        if cycles &- lastKeyboardPoll > Self.keyboardPollGap {
            pollingSince = cycles
        }
        lastKeyboardPoll = cycles
    }

    /// The screen's contents, hashed (to see whether anything's changing).
    func hashScreen() -> UInt64 {
        var hash: UInt64 = 0xCBF2_9CE4_8422_2325
        var i = 0
        while i < 0x5000 {
            hash = (hash ^ UInt64(ram[0x3000 + i])) &* 0x100_0000_01B3
            i += 1
        }
        return hash
    }

    /// At each field while watching for idle: is the machine still waiting?
    func checkWaiting() {
        screenHash = hashScreen()
        let screenChanged = screenHash != lastScreenHash && screenHash != previousScreenHash
        let busy = screenChanged || paste != nil || !keyEvents.isEmpty
            || ula.motorOn || drives.contains(where: \.spinning)
        if screenHash != lastScreenHash {
            previousScreenHash = lastScreenHash
            lastScreenHash = screenHash
        }
        if busy {
            lastActivity = cycles
        }
        let polling = cycles &- lastKeyboardPoll <= Self.keyboardPollGap
        if polling && cycles &- lastActivity >= Self.waitingCycles && cycles &- pollingSince >= Self.waitingCycles {
            reachedIdle = true
            stopRequested = true
        }
    }

    /// Watches for the CPU reaching `address` (nil stops watching).
    public func watch(address: UInt16?) {
        watchAddress = address
        reachedWatchAddress = false
        updateOpcodeHooks()
    }

    /// Runs until the machine is waiting for a key, with nothing left to
    /// type or paste, then a little longer. Returns false if that didn't
    /// happen within `maxSeconds`.
    @discardableResult
    public func runUntilIdle(maxSeconds: Double = 60) -> Bool {
        watchForIdle(true)
        defer { watchForIdle(false) }
        let deadline = cycles + UInt64(maxSeconds * 2_000_000)
        while !reachedIdle && cycles < deadline && !isStoppedByDebugger {
            run(cycles: Int(min(deadline - cycles, 200_000)))
        }
        guard reachedIdle else { return false }
        watchForIdle(false)
        run(seconds: 0.01)
        return true
    }

    /// Runs until the CPU is about to execute the instruction at `address`.
    @discardableResult
    public func runUntil(address: UInt16, maxSeconds: Double) -> Bool {
        watch(address: address)
        defer { watch(address: nil) }
        let deadline = cycles + UInt64(maxSeconds * 2_000_000)
        while !reachedWatchAddress && cycles < deadline && !isStoppedByDebugger {
            run(cycles: Int(min(deadline - cycles, 200_000)))
        }
        return reachedWatchAddress
    }

    // MARK: Loading programs

    /// Copies `bytes` into RAM at `address`.
    public func load(_ bytes: [UInt8], at address: UInt16) {
        for (offset, byte) in bytes.enumerated() {
            poke(address &+ UInt16(offset), byte)
        }
    }

    /// Installs a tokenised BASIC program at PAGE, as LOAD would.
    public func loadBASIC(_ program: [UInt8]) {
        let page = UInt16(peek(0x18)) << 8
        load(program, at: page)
        let top = page &+ UInt16(program.count)
        // TOP and the start of variables (LOMEM/VARTOP).
        for address: UInt16 in [0x02, 0x12] {
            poke(address, UInt8(truncatingIfNeeded: top))
            poke(address + 1, UInt8(truncatingIfNeeded: top >> 8))
        }
    }
}

extension Electron {
    /// The keyboard's state, for diagnostics: BREAK, the keys held and the
    /// scheduled key events.
    public var inputDescription: String {
        let held = (0..<14).filter { keyColumns[$0] != 0 }.map { "\($0):\(String(keyColumns[$0], radix: 2))" }
        return "break \(breakHeld) held [\(held.joined(separator: " "))] events \(keyEvents.count)"
    }
}

extension Electron {
    /// Runs until a tape's been loaded: until, once the motor's started,
    /// either it's been off for 20 seconds (loaders pause for less between
    /// files) or nothing's been read from the tape for 10 (a loader that
    /// waits for a key with the motor on), or the tape's run out, or
    /// `maxSeconds` of emulated
    /// time. `advance` runs the machine (a session may have its own way).
    /// Returns whether the motor started, and whether it finished in time.
    public func runUntilTapeLoaded(maxSeconds: Double, advance: ((Double) -> Void)? = nil) -> (started: Bool, finished: Bool) {
        let advance = advance ?? { self.run(seconds: $0) }
        var elapsed = 0.0, off = 0.0, quiet = 0.0
        var started = false, read = false
        var bytes = ula.tapeBytesRead
        while elapsed < maxSeconds {
            advance(0.1)
            elapsed += 0.1
            if ula.motorOn {
                started = true
                off = 0
            } else {
                off += 0.1
            }
            // (Quiet only counts with the motor on: between files a loader
            // may stop it to get on with something.)
            // Nor before the first byte (a tape may start with a long leader).
            if ula.tapeBytesRead != bytes || !ula.motorOn || !read {
                read = read || ula.tapeBytesRead != bytes
                bytes = ula.tapeBytesRead
                quiet = 0
            } else {
                quiet += 0.1
            }
            // (Or the tape's run out: nothing more's coming.)
            if started && (off >= 20 || quiet >= 10 || (tape?.isAtEnd ?? true)) { return (true, true) }
        }
        return (started, false)
    }
}
