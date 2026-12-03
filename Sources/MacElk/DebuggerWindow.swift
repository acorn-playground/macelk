import AppKit
import ElkCore
import SwiftUI

private let codeFont = Font.system(.body, design: .monospaced)
private let smallCodeFont = Font.system(.callout, design: .monospaced)

/// The 6502 debugger: the disassembly and memory, with the registers,
/// breakpoints, hardware and trace beside them. (After MacBeeb's.)
struct DebuggerWindow: View {
    static let windowID = "debugger"
    @Bindable var model: DebuggerModel
    var machineName: String

    var body: some View {
        HSplitView {
            VSplitView {
                DisassemblyView(model: model)
                    .frame(minHeight: 220, idealHeight: 430)
                MemoryView(model: model)
                    .frame(minHeight: 160, idealHeight: 260)
            }
            .frame(minWidth: 500, idealWidth: 620)
            DebuggerSidebar(model: model)
                .frame(minWidth: 300, idealWidth: 340)
        }
        .toolbar { DebuggerToolbar(model: model) }
        .navigationTitle("Debugger — \(machineName)")
        .navigationSubtitle(statusText)
        .onAppear { model.isVisible = true }
        .onDisappear { model.isVisible = false }
    }

    private var statusText: String {
        guard let snapshot = model.snapshot else { return "" }
        if let reason = snapshot.stopReason {
            return "Stopped: \(reason)"
        }
        return snapshot.isRunningCommand ? "Stepping…" : "Running"
    }
}

struct DebuggerToolbar: ToolbarContent {
    let model: DebuggerModel

    private static func function(_ key: Int) -> KeyEquivalent {
        KeyEquivalent(Character(UnicodeScalar(key)!))
    }

    var body: some ToolbarContent {
        ToolbarItemGroup(placement: .navigation) {
            Button { model.pauseOrContinue() } label: {
                Label(model.isStopped ? "Continue" : "Pause",
                      systemImage: model.isStopped ? "play.fill" : "pause.fill")
            }
            .keyboardShortcut("y", modifiers: [.command, .control])
            .help(model.isStopped ? "Continue (⌃⌘Y)" : "Pause (⌃⌘Y): at the next instruction")

            Button { model.run(.stepOver) } label: { Label("Step Over", systemImage: "arrow.turn.down.right") }
                .keyboardShortcut(Self.function(NSF6FunctionKey), modifiers: [])
                .help("Step over (F6): a JSR runs to the instruction after it")
                .disabled(!model.isStopped)
            Button { model.run(.stepInto) } label: { Label("Step Into", systemImage: "arrow.down.to.line") }
                .keyboardShortcut(Self.function(NSF7FunctionKey), modifiers: [])
                .help("Step into (F7): one instruction")
                .disabled(!model.isStopped)
            Button { model.run(.stepOut) } label: { Label("Step Out", systemImage: "arrow.up.to.line") }
                .keyboardShortcut(Self.function(NSF8FunctionKey), modifiers: [])
                .help("Step out (F8): until this subroutine or interrupt handler returns")
                .disabled(!model.isStopped)
        }
    }
}

// MARK: Disassembly

struct DisassemblyView: View {
    let model: DebuggerModel
    @State private var goTo = ""

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Text("Disassembly").font(.headline)
                Spacer()
                TextField("Go to address", text: $goTo)
                    .textFieldStyle(.roundedBorder)
                    .frame(width: 140)
                    .onSubmit(go)
                Button("PC") { model.view.disassemblyStart = nil }
                    .help("Follow the program counter")
                Button { shift(-1) } label: { Image(systemName: "chevron.up") }
                    .help("Earlier")
                Button { shift(1) } label: { Image(systemName: "chevron.down") }
                    .help("Later")
            }
            .padding(8)
            Divider()
            ScrollViewReader { proxy in
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 0) {
                        ForEach(model.snapshot?.disassembly ?? []) { line in
                            DisassemblyRow(line: line, stopped: model.isStopped, model: model)
                        }
                    }
                    .padding(.vertical, 4)
                }
                // Where it stops is in view, but running doesn't pull the
                // view about.
                .onAppear { scrollToPC(proxy) }
                .onChange(of: model.isStopped ? stoppedPC : nil) { scrollToPC(proxy) }
            }
            if let message = model.message {
                Divider()
                Label(message, systemImage: "exclamationmark.triangle.fill")
                    .font(.callout)
                    .foregroundStyle(.red)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(6)
            }
        }
    }

    private var stoppedPC: UInt16? {
        model.snapshot?.disassembly.first { $0.isPC }?.address
    }

    private func scrollToPC(_ proxy: ScrollViewProxy) {
        guard let pc = stoppedPC else { return }
        proxy.scrollTo(pc, anchor: UnitPoint(x: 0, y: 0.3))
    }

    private func go() {
        let text = goTo
        Task {
            if let address = await model.address(text) {
                model.view.disassemblyStart = UInt16(truncatingIfNeeded: address)
            } else {
                model.message = "Bad address: \(text)"
            }
        }
    }

    private func shift(_ direction: Int) {
        let lines = model.snapshot?.disassembly ?? []
        guard let first = lines.first else { return }
        if direction > 0 {
            model.view.disassemblyStart = lines[min(lines.count - 1, lines.count / 2)].address
        } else {
            model.view.disassemblyStart = first.address &- 64
        }
    }
}

struct DisassemblyRow: View {
    let line: DebugSnapshot.Line
    let stopped: Bool
    let model: DebuggerModel

    var body: some View {
        HStack(spacing: 8) {
            Button { model.toggleBreakpoint(at: line.address) } label: {
                HStack(spacing: 8) {
                    Circle()
                        .fill(line.breakpoints.isEmpty ? Color.clear
                              : line.breakpointEnabled ? Color.red : Color.red.opacity(0.3))
                        .overlay(Circle().stroke(Color.secondary.opacity(line.breakpoints.isEmpty ? 0.25 : 0), lineWidth: 1))
                        .frame(width: 10, height: 10)
                    Image(systemName: "arrowtriangle.right.fill")
                        .font(.caption2)
                        .foregroundStyle(line.isPC ? (stopped ? Color.accentColor : Color.secondary) : .clear)
                    Text(hex(line.address, 4)).foregroundStyle(.secondary)
                }
                // The whole gutter, not just the circle's outline (a clear
                // fill isn't clickable), and no gap between rows.
                .padding(.leading, 8)
                .padding(.vertical, 1)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .help(line.breakpoints.isEmpty ? "Set a breakpoint" : "Remove the breakpoint")
            Text(line.bytes.map { hex($0) }.joined(separator: " "))
                .foregroundStyle(.secondary)
                .frame(width: 80, alignment: .leading)
            Text(line.text)
            if let comment = line.comment {
                Text(comment).foregroundStyle(.tint)
            }
            Spacer()
        }
        .font(codeFont)
        .padding(.trailing, 8)
        .background(line.isPC ? Color.accentColor.opacity(stopped ? 0.18 : 0.08) : .clear)
        .contentShape(Rectangle())
        .contextMenu {
            Button("Run to Here") { model.run(.runTo(line.address)) }
            Button(line.breakpoints.isEmpty ? "Set Breakpoint" : "Remove Breakpoint") {
                model.toggleBreakpoint(at: line.address)
            }
            Button("Show in Memory") { model.view.memoryAddress = line.address & 0xFFF0 }
        }
    }
}

// MARK: Memory

struct MemoryView: View {
    let model: DebuggerModel
    @State private var addressText = ""
    @State private var editing: UInt16?
    @State private var editText = ""

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Text("Memory").font(.headline)
                Spacer()
                TextField("Address", text: $addressText)
                    .textFieldStyle(.roundedBorder)
                    .frame(width: 140)
                    .onSubmit(go)
                Button { page(-1) } label: { Image(systemName: "chevron.up") }
                    .help("Back 256 bytes")
                Button { page(1) } label: { Image(systemName: "chevron.down") }
                    .help("On 256 bytes")
            }
            .padding(8)
            Divider()
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    let memory = model.snapshot?.memory ?? []
                    let base = model.snapshot?.view.memoryAddress ?? 0
                    ForEach(0..<(memory.count / 16), id: \.self) { row in
                        memoryRow(row, memory: memory, base: base)
                    }
                }
                .padding(.vertical, 4)
            }
        }
    }

    private func memoryRow(_ row: Int, memory: [UInt8], base: UInt16) -> some View {
        HStack(spacing: 4) {
            Text(hex(base &+ UInt16(row * 16), 4)).foregroundStyle(.secondary)
                .padding(.trailing, 6)
            ForEach(0..<16, id: \.self) { column in
                let index = row * 16 + column
                let address = base &+ UInt16(index)
                let value = memory[index]
                let changed = model.previousMemory.count == memory.count && model.previousMemory[index] != value
                Text(hex(value))
                    .foregroundStyle(changed ? Color.orange : .primary)
                    .fontWeight(changed ? .bold : .regular)
                    .onTapGesture(count: 2) {
                        editing = address
                        editText = hex(value)
                    }
                    .popover(isPresented: Binding(get: { editing == address }, set: { if !$0 { editing = nil } })) {
                        TextField("Value", text: $editText)
                            .font(codeFont)
                            .frame(width: 80)
                            .padding()
                            .onSubmit {
                                let text = editText.hasPrefix("&") || editText.hasPrefix("$") ? editText : "&" + editText
                                if let v = parseNumber(text), (0...255).contains(v) {
                                    model.write(UInt8(v), at: address)
                                }
                                editing = nil
                            }
                    }
                if column == 7 { Text(" ") }
            }
            Text(String(memory[row * 16..<row * 16 + 16].map { b -> Character in
                b >= 32 && b < 127 ? Character(UnicodeScalar(b)) : "."
            }))
            .foregroundStyle(.secondary)
            .padding(.leading, 8)
        }
        .font(smallCodeFont)
        .padding(.horizontal, 8)
        .help("Double-click a byte to change it")
    }

    private func go() {
        let text = addressText
        Task {
            if let address = await model.address(text) {
                model.view.memoryAddress = UInt16(truncatingIfNeeded: address) & 0xFFF0
            } else {
                model.message = "Bad address: \(text)"
            }
        }
    }

    private func page(_ direction: Int) {
        model.view.memoryAddress &+= UInt16(bitPattern: Int16(direction * 256))
    }
}

// MARK: Sidebar

struct DebuggerSidebar: View {
    let model: DebuggerModel
    @AppStorage("MacElkDebuggerTab") private var tab = Tab.cpu

    enum Tab: String, CaseIterable {
        case cpu = "CPU", breakpoints = "Breakpoints", hardware = "Hardware", trace = "Trace"
    }

    var body: some View {
        VStack(spacing: 0) {
            Picker("", selection: $tab) {
                ForEach(Tab.allCases, id: \.self) { Text($0.rawValue).tag($0) }
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .padding(8)
            Divider()
            switch tab {
            case .cpu: RegistersView(model: model)
            case .breakpoints: BreakpointsView(model: model)
            case .hardware: DebugHardwareView(model: model)
            case .trace: TraceView(model: model)
            }
        }
    }
}

struct RegistersView: View {
    let model: DebuggerModel

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                if let snapshot = model.snapshot {
                    Grid(alignment: .leading, horizontalSpacing: 10, verticalSpacing: 6) {
                        ForEach(snapshot.registers) { register in
                            GridRow {
                                Text(register.name).font(codeFont).foregroundStyle(.secondary)
                                RegisterField(value: register.value, digits: register.digits, enabled: model.isStopped) {
                                    model.setRegister(register.name, to: $0)
                                }
                                Text(verbatim: "\(register.value)").font(smallCodeFont).foregroundStyle(.secondary)
                            }
                        }
                    }
                    HStack(spacing: 6) {
                        ForEach(snapshot.flags) { flag in
                            FlagButton(flag: flag, enabled: model.isStopped) {
                                model.setRegister(flag.name, to: flag.set ? 0 : 1)
                            }
                            .help(flagHelp(flag))
                        }
                    }
                    if !snapshot.atInstruction {
                        Label("Mid-instruction: step to finish it", systemImage: "info.circle")
                            .font(.callout).foregroundStyle(.secondary)
                    }
                    LabeledContent("ROM page") {
                        Text("\(snapshot.romPage) (\(snapshot.romPageName))")
                    }
                    .font(.callout)
                    LabeledContent("Cycle") {
                        Text("\(snapshot.cycles)").monospacedDigit()
                    }
                    .font(.callout)
                    Divider()
                    Text("Stack").font(.headline)
                    if snapshot.stack.isEmpty {
                        Text("Empty").font(.callout).foregroundStyle(.secondary)
                    }
                    Grid(alignment: .leading, horizontalSpacing: 12, verticalSpacing: 2) {
                        ForEach(snapshot.stack) { entry in
                            GridRow {
                                Text(hex(entry.address, 4)).foregroundStyle(.secondary)
                                Text(hex(entry.value))
                            }
                            .font(smallCodeFont)
                        }
                    }
                }
            }
            .padding(12)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private func flagHelp(_ flag: DebugSnapshot.Flag) -> String {
        let names = ["N": "Negative", "V": "Overflow", "D": "Decimal", "I": "Interrupts disabled", "Z": "Zero", "C": "Carry"]
        return "\(names[flag.name] ?? flag.name): \(flag.set ? "set" : "clear")"
    }
}

/// A flag, lit when set; clicking it (when stopped) flips it.
struct FlagButton: View {
    let flag: DebugSnapshot.Flag
    let enabled: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Text(flag.name)
                .font(codeFont.weight(.semibold))
                .frame(width: 30, height: 24)
                .foregroundStyle(flag.set ? Color.white : Color.secondary)
                .background(RoundedRectangle(cornerRadius: 6)
                    .fill(flag.set ? Color.accentColor : Color.secondary.opacity(0.12)))
                .contentShape(RoundedRectangle(cornerRadius: 6))
        }
        .buttonStyle(.plain)
        .disabled(!enabled)
        .opacity(enabled ? 1 : 0.6)
        .accessibilityLabel("\(flag.name) flag")
        .accessibilityValue(flag.set ? "set" : "clear")
    }
}

struct RegisterField: View {
    let value: Int
    let digits: Int
    let enabled: Bool
    let set: (Int) -> Void
    @State private var text = ""

    var body: some View {
        TextField("", text: $text)
            .font(codeFont)
            .textFieldStyle(.roundedBorder)
            .frame(width: digits == 4 ? 72 : 48)
            .disabled(!enabled)
            .onAppear { text = "&" + hex(value, digits) }
            .onChange(of: value) { text = "&" + hex(value, digits) }
            .onSubmit {
                if let v = parseNumber(text.hasPrefix("&") || text.hasPrefix("$") ? text : "&" + text) {
                    set(v)
                } else {
                    text = "&" + hex(value, digits)
                }
            }
    }
}

struct BreakpointsView: View {
    let model: DebuggerModel
    /// The breakpoint being edited in the form, if one is.
    @State private var editingID: Int?
    @State private var address = ""
    @State private var end = ""
    @State private var kind = "execute"
    @State private var romPage = -1
    @State private var condition = ""
    @State private var hitTarget = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            List {
                ForEach(model.snapshot?.breakpoints ?? []) { b in
                    row(b)
                }
            }
            .overlay {
                if model.snapshot?.breakpoints.isEmpty ?? true {
                    Text("Click beside an instruction in the disassembly to stop there, or add a breakpoint or watchpoint below.")
                        .font(.callout).foregroundStyle(.secondary).multilineTextAlignment(.center).padding()
                }
            }
            Divider()
            Form {
                TextField("Address", text: $address, prompt: Text("&1900 or expression"))
                TextField("To", text: $end, prompt: Text("optional end of range"))
                Picker("Stop on", selection: $kind) {
                    Text("Execute").tag("execute")
                    Text("Read").tag("read")
                    Text("Write").tag("write")
                    Text("Read or write").tag("access")
                }
                Picker("ROM page", selection: $romPage) {
                    Text("Any").tag(-1)
                    ForEach(0..<16, id: \.self) { page in
                        Text("\(page)").tag(page)
                    }
                }
                .help("Only while this paged ROM is selected, for &8000-&BFFF (BASIC is 10 or 11)")
                TextField("Condition", text: $condition, prompt: Text("e.g. A == &41 && [&70] != 0"))
                TextField("Hit count", text: $hitTarget, prompt: Text("stop from this hit on"))
                HStack {
                    Button(editingID == nil ? "Add Breakpoint" : "Update Breakpoint", action: save)
                        .keyboardShortcut(.defaultAction)
                    if editingID != nil {
                        Button("Cancel") { clearForm() }
                    }
                    Spacer()
                    Button("Remove All") { model.removeAllBreakpoints() }
                        .disabled(model.snapshot?.breakpoints.isEmpty ?? true)
                }
            }
            .padding(8)
        }
    }

    private func row(_ b: Breakpoint) -> some View {
        HStack {
            Toggle("", isOn: Binding(get: { b.enabled }, set: { on in
                var changed = b
                changed.enabled = on
                model.updateBreakpoint(changed)
            }))
            .labelsHidden()
            VStack(alignment: .leading) {
                Text(b.summary).font(smallCodeFont)
                if let detail = detail(b) {
                    Text(detail).font(.caption).foregroundStyle(.secondary)
                }
            }
            Spacer()
            Text("\(b.hitCount)").font(.caption).monospacedDigit().foregroundStyle(.secondary).help("Hits")
            Button { model.removeBreakpoint(id: b.id) } label: { Image(systemName: "minus.circle") }
                .buttonStyle(.borderless)
                .help("Remove")
        }
        .contextMenu {
            Button("Edit…") { edit(b) }
            Button("Show in Disassembly") { model.view.disassemblyStart = b.start }
            Button("Show in Memory") { model.view.memoryAddress = b.start & 0xFFF0 }
            Divider()
            Button("Remove") { model.removeBreakpoint(id: b.id) }
        }
        .onTapGesture(count: 2) { edit(b) }
    }

    private func detail(_ b: Breakpoint) -> String? {
        var parts: [String] = []
        if let page = b.romPage { parts.append("ROM page \(page)") }
        if let c = b.condition { parts.append("if \(c)") }
        if let h = b.hitTarget { parts.append("from hit \(h)") }
        return parts.isEmpty ? nil : parts.joined(separator: "; ")
    }

    private static let kinds: [String: Breakpoint.Kind] = ["execute": .execute, "read": .read, "write": .write, "access": .access]

    private func edit(_ b: Breakpoint) {
        editingID = b.id
        address = "&" + hex(b.start, 4)
        end = b.end == b.start ? "" : "&" + hex(b.end, 4)
        kind = Self.kinds.first { $0.value == b.kind }?.key ?? "execute"
        romPage = b.romPage.map(Int.init) ?? -1
        condition = b.condition ?? ""
        hitTarget = b.hitTarget.map(String.init) ?? ""
    }

    private func clearForm() {
        editingID = nil
        address = ""
        end = ""
        condition = ""
        hitTarget = ""
        romPage = -1
    }

    private func save() {
        let (text, endText) = (address, end)
        let breakpointKind = Self.kinds[kind] ?? .execute
        let condition = self.condition.trimmingCharacters(in: .whitespaces)
        let hits = Int(hitTarget.trimmingCharacters(in: .whitespaces))
        let page = romPage >= 0 ? UInt8(romPage) : nil
        let editing = model.snapshot?.breakpoints.first { $0.id == editingID }
        Task {
            guard let start = await model.address(text) else {
                model.message = "Bad address: \(text)"
                return
            }
            var last = start
            if !endText.isEmpty {
                guard let value = await model.address(endText) else {
                    model.message = "Bad address: \(endText)"
                    return
                }
                last = value
            }
            var b = Breakpoint(kind: breakpointKind, start: UInt16(truncatingIfNeeded: start),
                               end: UInt16(truncatingIfNeeded: last), romPage: page,
                               condition: condition.isEmpty ? nil : condition, hitTarget: hits)
            if let editing {
                b.id = editing.id
                b.enabled = editing.enabled
                model.updateBreakpoint(b)
            } else {
                model.addBreakpoint(b)
            }
            clearForm()
        }
    }
}

struct DebugHardwareView: View {
    let model: DebuggerModel

    var body: some View {
        List {
            ForEach(model.snapshot?.hardware ?? []) { section in
                Section(section.name) {
                    ForEach(section.rows) { row in
                        HStack(alignment: .firstTextBaseline) {
                            Text(row.label).foregroundStyle(.secondary)
                            Spacer()
                            Text(row.value).font(smallCodeFont).multilineTextAlignment(.trailing)
                                .textSelection(.enabled)
                        }
                        .font(.callout)
                    }
                }
            }
        }
    }
}

struct TraceView: View {
    let model: DebuggerModel

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Toggle("Record the last 10,000 instructions", isOn: Binding(
                get: { model.snapshot?.tracing ?? false },
                set: { model.setTracing($0) }
            ))
            .padding(8)
            Divider()
            ScrollViewReader { proxy in
                List(model.snapshot?.trace ?? []) { line in
                    HStack(spacing: 8) {
                        Text(hex(line.entry.pc, 4)).foregroundStyle(.secondary)
                        Text(line.text).frame(width: 120, alignment: .leading)
                        Text(line.entry.registerText).foregroundStyle(.secondary)
                    }
                    .font(smallCodeFont)
                    .id(line.id)
                }
                .onChange(of: model.snapshot?.trace.last?.entry.cycle) {
                    if let last = model.snapshot?.trace.last { proxy.scrollTo(last.id, anchor: .bottom) }
                }
                .overlay {
                    if !(model.snapshot?.tracing ?? false) {
                        Text("Turn recording on to see the instructions that led to a stop, newest last.")
                            .font(.callout).foregroundStyle(.secondary).multilineTextAlignment(.center).padding()
                    }
                }
            }
        }
    }
}
