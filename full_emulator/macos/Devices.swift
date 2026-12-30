import AppKit
import SwiftUI
import UniformTypeIdentifiers

// [OBSERVER DEV-01] The Rust session owns the register list and addresses.
// Pinning copies the last displayed values. It never touches the worker.
enum DeviceGroup: String, CaseIterable, Identifiable {
    case reset = "Reset", timers = "Timers", pit = "PIT", can = "CAN", adc = "ADC", inputs = "Inputs"
    var id: Self { self }
    var title: String { self == .timers ? "eMIOS" : rawValue }
}

struct DeviceValue: Identifiable {
    let group: DeviceGroup
    let id: String
    let address: UInt32
    let bits: Int
    let value: UInt32?
    init?(_ descriptor: Substring, _ fields: [String:String]) {
        let items = descriptor.split(separator: "@")
        guard items.count == 4, let bank = DeviceGroup(rawValue:String(items[0])),
            let a = UInt32(items[2]), let width = Int(items[3]), [1, 16, 32].contains(width),
            (a == 0) == (width == 1) else { return nil }
        group = bank
        id = String(items[1])
        address = a
        bits = width
        value = fields[id].flatMap { UInt32($0) }
    }
    var location: String { bits == 1 ? "" : String(format:"0x%08X", address) }
    var display: String {
        guard let value else { return "—" }
        if bits == 1 { return value == 1 ? "Enabled" : "Gated" }
        return String(format: bits == 16 ? "0x%04X" : "0x%08X", value)
    }
    func detail(_ fields: [String:String]) -> String {
        guard let v = value else { return "Unavailable" }
        if bits == 1 { return "Peripheral clock" }
        switch id {
        case "RGM_FES":
            var list = [String]()
            if v & 8 != 0 { list.append("Checkstop") }
            if v & 4 != 0 { list.append("Software") }
            return list.isEmpty ? "Functional reset flags" : list.joined(separator: " + ")
        case "RGM_DES": return v & 0x8000 != 0 ? "Power-on flag set" : "Destructive reset flags"
        case "RGM_FERD": return v & 8 == 0 ? "Checkstop resets CPU" : "Checkstop reset disabled"
        case "ME_GS": return v & (1 << 27) == 0 ? "Current mode \(v >> 28)" : "Switching mode"
        case "ME_ME": return "Mode enable mask"
        case "ME_IS": return "Mode interrupt flags"
        case "ME_IMTS": return "Invalid transition flags"
        case "WKPU_WISR": return "Wake flags"
        case "WKPU_IRER": return "Wake interrupt enables"
        case "WKPU_WRER": return "Wake request enables"
        case "INTC_CPR": return "Current priority"
        case "INTC_IACKR": return "Vector register"
        case "ADC_MSR":
            let phase = ["Idle", "Power down", "Waiting", "—", "Sampling", "—", "Converting", "—"][Int(v & 7)]
            return v & 0x01100000 != 0 ? "\(phase)  CH\((v >> 9) & 127)" : phase
        case "ADC_WTISR": return "Threshold flags"
        case "ADC_WTIMR": return "Threshold enables"
        default: break
        }
        if group == .inputs {
            // Only the *current* alignment setting is visible in a snapshot.
            let left = (fields["ADC_MCR"].flatMap { UInt32($0) } ?? 0) & (1 << 30) != 0
            let code = (v >> (left ? 6 : 0)) & 1023
            let state = v & (1 << 19) != 0 ? "Unread" : "Valid bit clear"
            return "\(code)  \(state)" + (v & (1 << 16) != 0 ? "  Inj." : "")
        }
        if group == .timers {
            if id.hasSuffix("_MCR") { return v & (1 << 28) == 0 ? "Time base off" : "Time base enabled" }
            if id.hasSuffix("_UCDIS") { return "Disabled channels" }
            if id.hasSuffix("_GFLAG") { return "Channel flags" }
            if id.hasSuffix("_OUDIS") { return "Update disable mask" }
        }
        if id.hasSuffix("_ECR") { return "RX \((v >> 8) & 255)   TX \(v & 255)" }
        if id.hasSuffix("_TIMER") { return "Free-running timer" }
        if id.hasSuffix("_CVAL") { return "\(v) counts" }
        if id.hasSuffix("_TCTRL") { return v & 1 != 0 ? "Counting enabled" : "Disabled" }
        return ""
    }
}

struct DeviceSnapshot {
    let tick: String
    let pc: String
    let rows: [DeviceValue]
    let values: [String:UInt32]
    init(_ r: Reading) {
        tick = r.fields["tick"] ?? ""
        pc = "0x" + r.hex("pc")
        rows = (r.fields["deviceMap"] ?? "").split(separator: ",").compactMap { DeviceValue($0, r.fields) }
        values = rows.reduce(into: [:]) { $0[$1.id] = $1.value }
    }
    func csv(comparedTo pin: DeviceSnapshot?) -> Data {
        var output = "tick,pc,group,register,address,bits,value,pinned_tick,pinned_pc,pinned_value\n"
        for row in rows {
            let now = row.value.map(String.init) ?? ""
            let then = pin?.values[row.id].map(String.init) ?? ""
            let fields = [tick, pc, row.group.rawValue, row.id, row.location, String(row.bits),
                          now, pin?.tick ?? "", pin?.pc ?? "", then]
            output += fields.joined(separator: ",") + "\n"
        }
        return Data(output.utf8)
    }
}

struct DevicesView: View {
    let r: Reading
    @Binding var group: DeviceGroup
    @Binding var pin: DeviceSnapshot?
    @State private var message = ""
    private func column(_ value: String, _ width: CGFloat) -> some View {
        Text(value).lineLimit(1).frame(width: width, alignment: .leading)
    }
    private func export(_ snapshot: DeviceSnapshot) {
        let bytes = snapshot.csv(comparedTo: pin)
        let file = NSSavePanel()
        file.title = "Save all device groups"
        file.allowedContentTypes = [.commaSeparatedText]
        file.nameFieldStringValue = "ipc-devices-\(snapshot.tick).csv"
        if file.runModal() == .OK, let url = file.url {
            do { try bytes.write(to: url, options: .withoutOverwriting) }
            catch { message = error.localizedDescription }
        }
    }
    var body: some View {
        let now = DeviceSnapshot(r)
        let rows = now.rows.filter { $0.group == group }
        VStack(spacing: 7) {
            HStack(spacing: 9) {
                Picker("Device group", selection: $group) {
                    ForEach(DeviceGroup.allCases) { g in Text(g.title).tag(g) }
                }.labelsHidden().pickerStyle(.segmented).frame(width: 390)
                Spacer()
                if let pin {
                    Text(pin.pc + "  ·  tick " + pin.tick).font(.caption.monospacedDigit()).foregroundColor(.dim)
                        .lineLimit(1).minimumScaleFactor(0.85).help("Pinned at " + pin.pc + ", tick " + pin.tick)
                }
                Button(pin == nil ? "Pin values" : "Unpin") { pin = pin == nil ? now : nil }
                    .disabled(now.rows.isEmpty && pin == nil)
                Button("Save CSV…") { export(now) }.disabled(now.rows.isEmpty)
                    .help("Export every group, including the pinned values if available.")
            }
            HStack(spacing: 8) {
                column("Register", 144)
                column("Address", 116)
                column("Current", 115)
                column("Pinned", 115)
                Text(group == .inputs ? "Code at current alignment" : "Detail")
                Spacer(minLength: 0)
            }.font(.caption).foregroundColor(.dim).padding(.horizontal, 10)
            ScrollView {
                LazyVStack(spacing: 0) {
                    ForEach(Array(rows.enumerated()), id: \.element.id) { index, row in
                        let old = pin?.rows.first(where: { $0.id == row.id })
                        let changed = old != nil && old?.value != row.value
                        HStack(spacing: 8) {
                            column(row.id, 144)
                            column(row.location.isEmpty ? "—" : row.location, 116).foregroundColor(.dim)
                            column(row.display, 115).foregroundColor(changed ? .amber : .signal)
                            column(old?.display ?? "—", 115).foregroundColor(.dim)
                            Text(row.detail(r.fields)).lineLimit(1)
                            Spacer(minLength: 0)
                        }.frame(height: 24).padding(.horizontal, 10)
                            .background(index.isMultiple(of: 2) ? Color.white.opacity(0.04) : .clear)
                    }
                }.font(.system(size: 12, design: .monospaced)).textSelection(.enabled)
            }.id(group).background(Color.graphite).overlay {
                if rows.isEmpty { Text("Device readings appear after power-on.").foregroundColor(.dim) }
            }
        }.frame(height: 360)
        .alert("Unable to save device readings", isPresented: Binding(get: { !message.isEmpty },
            set: { if !$0 { message = "" } })) { Button("OK") { message = "" } }
            message: { Text(message) }
    }
}
