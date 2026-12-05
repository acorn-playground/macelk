import ElkCore
import ElkHost
import Testing

/// F1 to F10 are FUNC with 1 to 0: the OS only reads FUNC with a digit if
/// FUNC was already down when the digit went down.
struct FunctionKeyTests {
    static let f1: UInt16 = 0x7A

    /// Plays translator actions into the machine, a pause as running time.
    static func play(_ actions: [KeyboardTranslator.Action], on machine: Electron) {
        for action in actions {
            switch action {
            case .key(let key, let down): machine.setKey(key, down: down)
            case .pause(let seconds): machine.run(cycles: Int(seconds * 2_000_000))
            case .tapCapsLock: break
            }
        }
    }

    @Test func f1HoldsFuncBeforeTheDigit() {
        var translator = KeyboardTranslator()
        let actions = translator.keyDown(keyCode: Self.f1, characters: nil, modifiers: [], isRepeat: false)
        #expect(actions == [.key(.capsLockFunc, down: true), .pause(seconds: KeyboardTranslator.functionLead),
                            .key(.digit1, down: true)])
    }

    @Test func f1RunsKey1() {
        let machine = bootedElectron()
        machine.type("*KEY1 PRINT\"FKEY\"|M\n")
        machine.run(cycles: 6_000_000)
        var translator = KeyboardTranslator()
        Self.play(translator.keyDown(keyCode: Self.f1, characters: nil, modifiers: [], isRepeat: false), on: machine)
        machine.run(cycles: 160_000)
        Self.play(translator.keyUp(keyCode: Self.f1), on: machine)
        machine.run(cycles: 1_600_000)
        #expect(machine.screenText().contains("FKEY"))
    }

    @Test func funcPressedWithTheDigitIsNotAFunctionKey() {
        let machine = bootedElectron()
        machine.type("*KEY1 PRINT\"FKEY\"|M\n")
        machine.run(cycles: 6_000_000)
        machine.setKey(.capsLockFunc, down: true)
        machine.setKey(.digit1, down: true)
        machine.run(cycles: 160_000)
        machine.setKey(.digit1, down: false)
        machine.setKey(.capsLockFunc, down: false)
        machine.run(cycles: 1_600_000)
        #expect(!machine.screenText().contains("FKEY"))
    }
}
