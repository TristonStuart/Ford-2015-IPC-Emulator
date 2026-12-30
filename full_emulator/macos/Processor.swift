import SwiftUI

// Host debugger only. Input is a boundary snapshot from the process
// pipe. Labels never select paths in the CPU or the board.
private enum StopKind: String, CaseIterable, Identifiable {
    case pc = "Program counter"
    case reset = "Guest reset"
    case standby = "Standby entry"
    case exception = "CPU exception"
    case irq = "Interrupt"
    case scan = "LCD scan"
    case can0 = "CAN0 bus-off"
    case can1 = "CAN1 bus-off"
    var id: Self { self }
    func target(_ value: String) -> String? {
        let input = value.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        switch self {
        case .pc:
            let hex = input.hasPrefix("0x") ? String(input.dropFirst(2)) : input
            guard let n = UInt32(hex, radix: 16), n.isMultiple(of: 2) else { return nil }
            return String(format: "0x%08x", n)
        case .irq:
            if input.isEmpty { return "irq" }
            guard let n = UInt16(input) else { return nil }
            return "irq@\(n)"
        case .reset: return "reset"
        case .standby: return "standby"
        case .exception: return "exception"
        case .scan: return "scan"
        case .can0: return "bus-off@0"
        case .can1: return "bus-off@1"
        }
    }
}

enum ProcessorPage { case registers, events, devices }

struct ProcessorView: View {
    @ObservedObject var model: Workbench
    @State var page: ProcessorPage = .registers
    @State var deviceGroup: DeviceGroup = .reset
    @State var devicePin: DeviceSnapshot? = nil
    @State private var kind = StopKind.pc
    @State private var input = ""
    private var r: Reading { model.reading }
    private var target: String? { kind.target(input) }
    private var active: String? { model.connected ? r.fields["armed"] : model.onBootStop }
    private var history: [[Substring]] {
        (r.fields["recent"] ?? "").split(separator: ",").reversed().map { $0.split(separator: "@") }
    }
    private let special = [
        ["pc", "msr", "cr", "xer"],
        ["lr", "ctr", "ivpr", "esr"],
        ["srr0", "srr1", "csrr0", "csrr1"],
        ["dear", "mcsr", "sp", "stopPC"],
        ["dsrr0", "dsrr1", "sprg0", "sprg1"],
        ["hid0", "hid1", "bucsr", "pid"],
        ["pir", "pvr", "svr", "busHeld"],
    ]
    private func register(_ name: String) -> some View {
        HStack(spacing: 6) {
            Text(name == "stopPC" ? "CHKPC" : name == "busHeld" ? "WAIT" : name.uppercased())
                .foregroundColor(.dim).frame(width: 43, alignment: .leading)
            Text(r.fields[name] == nil ? "--------" : r.hex(name))
                .foregroundColor(name == "pc" ? .signal : .primary).textSelection(.enabled)
        }
    }
    private var registers: some View {
        Grid(horizontalSpacing: 14, verticalSpacing: 8) {
            ForEach(special.indices, id: \.self) { i in
                GridRow {
                    ForEach(special[i], id: \.self) { key in register(key) }
                }
            }
            Divider().gridCellUnsizedAxes(.horizontal)
            ForEach(0..<8, id: \.self) { row in
                GridRow {
                    ForEach(0..<4, id: \.self) { column in register("r\(8 * column + row)") }
                }
            }
        }.font(.system(size: 12, design: .monospaced))
    }
    private var trace: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                Text("Attempted PC")
                Spacer()
                Text("Reference tick")
            }.foregroundColor(.dim).font(.caption)
            ScrollView {
                if history.isEmpty {
                    Text("Enable history to record the next instruction positions.")
                        .foregroundColor(.dim).font(.caption)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(10)
                } else {
                    let items = history
                    ForEach(items.indices, id: \.self) { index in
                        let row = items[index]
                        if row.count == 3 {
                            HStack {
                                Text(row[0])
                                    .foregroundColor(index == 0 ? .signal : .primary)
                                Spacer()
                                Text(row[1]).foregroundColor(.dim)
                            }
                            .help("Before this attempt, \(row[2]) instructions had retired.")
                            .padding(.horizontal, 8).padding(.vertical, 2)
                            .background(index.isMultiple(of: 2) ? Color.white.opacity(0.035) : .clear)
                        }
                    }
                }
            }
            .font(.system(size: 12, design: .monospaced)).textSelection(.enabled)
            .background(Color.graphite)
        }.frame(width: 252, height: 360)
    }
    private var status: String {
        if let fault = r.error { return fault }
        if let stopped = r.fields["stopped"] {
            if stopped == "exception", let kind = r.fields["exception"] {
                return kind + " at 0x" + r.hex("exceptionPC")
            }
            if stopped == "reset", let cause = r.fields["reset"] {
                return "Stopped after \(cause) reset"
            }
            return "Stopped at \(stopped)"
        }
        if let active {
            return (model.connected ? "Armed for " : "Armed before power on for ") + active
        }
        if !model.connected { return "Ignition off" }
        if r["standby"] != 0 { return model.paused ? "Standby paused. Resume for wake events." : "Standby" }
        if r["busClockStopped"] != 0 { return "Waiting for graphics clock" }
        if r["busHeld"] != 0 { return "Waiting for bus" }
        return model.paused ? "Paused" : "Running"
    }
    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(spacing: 10) {
                Text("Processor").font(.title2.weight(.semibold))
                Picker("View", selection: $page) {
                    Text("Registers").tag(ProcessorPage.registers)
                    Text("Events").tag(ProcessorPage.events)
                    Text("Devices").tag(ProcessorPage.devices)
                }.labelsHidden().pickerStyle(.segmented).frame(width: 245)
                Spacer()
                if model.connected {
                    Button(model.paused ? "Resume" : "Pause") { model.paused.toggle() }
                        .disabled(r.error != nil)
                    Button("Step") { model.step() }.disabled(!model.paused || r.error != nil || r["standby"] != 0)
                    Button("Checkpoint") { model.mark() }
                    Button("Restore") { model.restore() }.disabled(r["saved"] == 0)
                } else {
                    Button("Power on") { model.power() }.disabled(!model.profile.complete)
                }
                Button("Done") { model.processorPanel = false }.keyboardShortcut(.cancelAction)
            }
            Divider()
            HStack(spacing: 8) {
                Picker("Stop on", selection: $kind) {
                    ForEach(StopKind.allCases) { option in Text(option.rawValue).tag(option) }
                }.frame(width: 228).onChange(of: kind) { _, _ in input = "" }
                if kind == .pc || kind == .irq {
                    TextField(kind == .pc ? "Hex address" : "Any or decimal", text: $input)
                        .frame(width: 120)
                        .onSubmit { if let target { model.arm(target) } }
                }
                Button("Arm once") { model.arm(target) }.disabled(target == nil)
                Button("Clear") { model.arm(nil) }.disabled(active == nil && r.fields["stopped"] == nil)
                Spacer()
                Toggle("PC history", isOn: Binding(
                    get: { model.connected ? r["history"] > 0 : model.onBootHistory },
                    set: { model.setHistory($0) }))
                    .help("Keep the 48 most recent attempted instruction addresses, newest first.")
            }
            HStack {
                Text(status).lineLimit(1).foregroundColor(r.error != nil ? .amber : .signal)
                Spacer()
                if page == .devices && r.fields["pc"] != nil {
                    Text("PC 0x" + r.hex("pc"))
                }
                Text("Retired \(r["ops"])    Tick \(r["tick"])")
            }.font(.system(size: 12, design: .monospaced))
            Divider()
            switch page {
            case .events:
                EventsView(r: r)
            case .devices:
                DevicesView(r: r, group: $deviceGroup, pin: $devicePin)
            case .registers:
                HStack(alignment: .top, spacing: 18) {
                    registers
                    Divider().frame(height: 360)
                    trace
                }
            }
            Divider()
            Text(page == .devices
                ? "Read-only at the displayed tick. Pin a reference, then step or resume. Changed values appear in amber."
                : "PC stops before fetch. Event stops follow delivery. CHKPC is the last checkstop address. Registers are read-only.")
                .font(.caption).foregroundColor(.dim)
        }.padding(22).frame(width: 850)
            .background(Color.panel).preferredColorScheme(.dark)
    }
}
