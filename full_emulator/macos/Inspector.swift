import AppKit
import SwiftUI

struct Inspector: View {
    @ObservedObject var model: Workbench
    @ObservedObject var log: MonitorLog
    @State var filter = ""
    @State var capture: [String]?
    @State var bus = 1
    @State var extended = false
    @State var identifier = ""
    @State var data = ""
    @State var error = ""
    @State var showDetails = false
    func metric(_ title: String, _ value: String) -> some View {
        HStack {
            Text(title).foregroundColor(.dim)
            Spacer()
            Text(value).textSelection(.enabled)
        }.font(.system(size: 12, design: .monospaced))
    }
    private func transmit() {
        let id = identifier.trimmingCharacters(in: .whitespaces).lowercased().replacingOccurrences(
            of: "0x", with: "")
        let bytes = data.uppercased().filter { !$0.isWhitespace }
        guard let n = UInt32(id, radix: 16), n <= (extended ? 0x1fff_ffff : 0x7ff) else {
            error = "Identifier is out of range."
            return
        }
        let remote = bytes.count == 2 && bytes.first == "R" && "012345678".contains(bytes.last!)
        guard
            remote
                || (bytes.count <= 16 && bytes.count % 2 == 0
                    && bytes.allSatisfy({ $0.isASCII && $0.isHexDigit }))
        else {
            error = "Enter 0–8 hex bytes or R0–R8."
            return
        }
        error = ""
        model.send(
            bus: bus, format: extended ? "x" : "s", id: String(n, radix: 16),
            data: bytes.isEmpty ? "-" : bytes)
    }
    var visible: [String] {
        let rows = capture ?? log.rows
        if filter.isEmpty { return Array(rows.suffix(160).reversed()) }
        return Array(rows.reversed().filter { $0.localizedCaseInsensitiveContains(filter) }.prefix(160))
    }
    var body: some View {
        let r = model.reading
        return VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("Hardware monitor").font(.title2.weight(.semibold))
                Spacer()
                Button(model.paused ? "Resume" : "Pause") { model.paused.toggle() }.disabled(
                    !model.connected || r.error != nil)
                Button("Step") { model.step() }.disabled(!model.connected || !model.paused || r.error != nil)
                Button("Checkpoint") { model.mark() }.disabled(!model.connected)
                Button("Restore") { model.restore() }.disabled(r["saved"] == 0)
                Button("Done") { model.monitor = false }.keyboardShortcut(.cancelAction)
            }
            Divider()
            HStack(alignment: .top, spacing: 22) {
                VStack {
                    metric("PC", r.hex("pc"))
                    metric("MSR", r.hex("msr"))
                    metric("Link", r.hex("lr"))
                    metric("SP", r.hex("sp"))
                    metric("System", String(r["hz"] / 1_000_000) + " MHz")
                    metric("Phase", r.fields["phase"] ?? "Off")
                    metric("Retired", String(r["ops"]))
                }
                Divider()
                VStack {
                    metric("Interrupts", String(r["irq"]))
                    metric("Exceptions", String(r["exceptions"]))
                    metric("DMA", String(r["dma"]))
                    metric("Scans", String(r["scans"]))
                    metric("EEPROM R / W", "\(r["reads"]) / \(r["writes"])")
                    metric("Resets", "\(r["resets"]) " + (r.fields["reset"] ?? ""))
                    metric("Checkstops", String(r["stops"]))
                }
                Divider()
                VStack {
                    metric("Unmodeled", String(r["unknown"]))
                    metric("Bus errors¹", String(r["disputed"]))
                    metric("Last stop PC", r["stops"] > 0 ? r.hex("stopPC") : "—")
                    metric("Bus address", r["stops"] > 0 ? r.hex("stopAddress") : "—")
                    metric("SGL edges", String(r["edges"]))
                    metric("CAN0 RX / TX", "\(r["rx0"]) / \(r["tx0"])")
                    metric("CAN1 RX / TX", "\(r["rx1"]) / \(r["tx1"])")
                }
            }.frame(height: 145)
            Text(
                "¹ Distinct addresses. "
                    + (model.coverage == "Strict"
                        ? "Missing eMIOS slots can trigger a checkstop reset."
                        : "Compatibility discards writes to absent eMIOS slots and returns zero on reads.")
            )
            .font(.system(size: 11)).foregroundColor(.amber)
            HStack(spacing: 10) {
                Text("OBDX FT").font(.system(size: 12, weight: .semibold, design: .monospaced))
                if model.serialPath.isEmpty {
                    Text(model.serialDetail.isEmpty ? "Local virtual serial port" : model.serialDetail)
                        .foregroundColor(.dim).lineLimit(2)
                } else {
                    Circle().fill(model.attached ? Color.green : Color.amber).frame(width: 7, height: 7)
                    Text(model.serialPath).font(.system(size: 12, design: .monospaced)).textSelection(
                        .enabled)
                    Button("Copy") {
                        NSPasteboard.general.clearContents()
                        NSPasteboard.general.setString(model.serialPath, forType: .string)
                    }
                    if let mode = r.fields["ft"] {
                        Text("\(mode)   CAN\(r["ftBus"])   \(r["ftHz"]/1000) kb/s").foregroundColor(.dim)
                        if r["ftMiss"] > 0 { Text("Rate mismatch").foregroundColor(.amber) }
                    } else {
                        Text("Waiting for client").foregroundColor(.dim)
                    }
                }
                Spacer()
                Button(model.serialPath.isEmpty ? "Open serial" : "Close serial") { model.togglePort() }
                    .disabled(!model.connected)
            }.font(.system(size: 12))
            Divider()
            HStack(spacing: 8) {
                Text("Virtual CAN").font(.headline)
                Text(
                    "Overruns \(r["over0"]+r["over1"])   ·   Rate mismatches \(r["mismatch0"]+r["mismatch1"])"
                ).font(.caption).foregroundColor(.dim)
                Spacer()
                TextField("Filter frames", text: $filter).frame(width: 135)
                Button(capture == nil ? "Freeze list" : "Live list") {
                    capture = capture == nil ? log.rows : nil
                }
                Button("Clear") {
                    log.clear()
                    capture = nil
                }
            }
            VStack(alignment: .leading, spacing: 0) {
                Text(
                    "   Tick       Bus  Source    ID       Type  DLC   Data                  Mailbox  Outcome"
                )
                .font(.system(size: 11, weight: .semibold, design: .monospaced)).foregroundColor(.dim)
                .padding(.vertical, 5).padding(.leading, 8)
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 0) {
                        ForEach(Array(visible.enumerated()), id: \.offset) { i, item in
                            let line = Array(item.split(separator: " ")).map(String.init)
                            if line.count == 9 {
                                Text(row(line)).font(.system(size: 11.5, design: .monospaced))
                                    .foregroundColor(
                                        line[7] == "RateMismatch" || line[7] == "Overrun"
                                            ? Color.amber : line[2] == "IPC" ? Color.signal : .white
                                    )
                                    .padding(.horizontal, 8).frame(
                                        maxWidth: .infinity, minHeight: 19, alignment: .leading
                                    )
                                    .background(i % 2 == 0 ? Color.white.opacity(0.035) : Color.clear)
                            }
                        }
                    }
                }.background(Color.black.opacity(0.32))
            }.frame(height: 195)
            HStack {
                Picker("Wire", selection: $bus) {
                    Text("CAN0").tag(0)
                    Text("CAN1").tag(1)
                }.labelsHidden().frame(width: 85)
                Toggle("29-bit", isOn: $extended)
                TextField("ID (hex)", text: $identifier).frame(width: 95)
                TextField("Hex bytes or RTR length", text: $data)
                Button("Send frame", action: transmit).disabled(!model.connected || model.paused)
            }
            Text(
                error.isEmpty
                    ? "Local virtual wires only. Newest 160 matching frames from the last 1,200. Freeze list leaves the CPU running."
                    : error
            )
            .font(.caption).foregroundColor(error.isEmpty ? Color.dim : Color.amber)
        }.padding(22).frame(width: 820).background(Color.panel).preferredColorScheme(.dark)
    }
    func row(_ l: [String]) -> String {
        let fields = [l[0], l[1], l[2], l[3], l[4], l[5], l[6], l[8] == "-1" ? "—" : l[8], l[7]]
        return zip(fields, [13, 5, 10, 10, 6, 6, 21, 9, 16]).map {
            $0.padding(toLength: $1, withPad: " ", startingAt: 0)
        }.joined()
    }
}
