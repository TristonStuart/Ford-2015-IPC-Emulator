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
    @ViewBuilder
    private func flashLine(_ key: String, _ title: String) -> some View {
        let r = model.reading
        let phase = r.fields[key + "Phase"] ?? "Idle"
        let active = ["Programs", "Erases", "Protected", "Failures", "Interrupted", "Waits", "Blocked", "Reads"]
            .contains { r[key + $0] > 0 }
        if phase != "Idle" || active {
            HStack(spacing: 13) {
                Text(title + "  " + phase).foregroundColor(.primary)
                if key == "dflash" { Text("Reads  \(r["dflashReads"])") }
                Text("P / E  \(r[key + "Programs"]) / \(r[key + "Erases"])")
                Text("Protected  \(r[key + "Protected"])")
                Text("Failures  \(r[key + "Failures"])")
                Text("Interrupted  \(r[key + "Interrupted"])")
                Text("Waits  \(r[key + "Waits"])")
                Text("Blocked  \(r[key + "Blocked"])")
            }.font(.system(size: 11, design: .monospaced)).foregroundColor(.dim)
        }
    }
    var body: some View {
        let r = model.reading
        return VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("Hardware monitor").font(.title2.weight(.semibold))
                Spacer()
                Button(model.paused ? "Resume" : "Pause") { model.paused.toggle() }.disabled(
                    !model.connected || r.error != nil)
                Button("Step") { model.step() }.disabled(!model.connected || !model.paused || r.error != nil || r["standby"] != 0)
                Button("Checkpoint") { model.mark() }.disabled(!model.connected)
                Button("Restore") { model.restore() }.disabled(r["saved"] == 0)
                Button("Done") { model.monitor = false }.keyboardShortcut(.cancelAction)
            }
            Divider()
            HStack(alignment: .top, spacing: 22) {
                VStack {
                    metric("PC", (r.fields["region"] ?? "") + " " + r.hex("pc"))
                    metric("MSR", r.hex("msr"))
                    metric("Link", r.hex("lr"))
                    metric("SP", r.hex("sp"))
                    metric("System", String(r["hz"] / 1_000_000) + " MHz")
                    metric("Phase", r.fields["phase"] ?? "Off")
                    metric("Retired", String(r["ops"]))
                    metric("I²C1 NACK", String(r["nacks"]))
                    metric("Timing", r.fields["timing"] ?? "—")
                }
                Divider()
                VStack {
                    metric("Interrupts", String(r["irq"]))
                    metric("Exceptions", String(r["exceptions"]))
                    metric("DMA", String(r["dma"]))
                    metric("Scans", String(r["scans"]) + (r["panelMilliHz"] > 0 ? String(format: "  %.2f Hz", Double(r["panelMilliHz"]) / 1000) : ""))
                    metric("EEPROM R / W", "\(r["reads"]) / \(r["writes"])")
                    metric("Resets", "\(r["resets"]) " + (r.fields["reset"] ?? ""))
                    metric("Checkstops", String(r["stops"]))
                    metric("I²C1 bytes", String(r["i2cBytes"]))
                    metric("Flash waits", r.fields["flashWait"] ?? "—")
                }
                Divider()
                VStack {
                    metric("Unmodeled", String(r["unknown"]))
                    metric("Bus / slots¹", "\(r["disputed"]) / \(r["assumed"])")
                    metric("Last stop PC", r["stops"] > 0 ? r.hex("stopPC") : "—")
                    metric("Bus address", r["stops"] > 0 ? r.hex("stopAddress") : "—")
                    metric("SGL edges", String(r["edges"]))
                    metric("I²C1 model", model.profile.i2cMode.rawValue)
                    metric("CAN0 RX / TX", "\(r["rx0"]) / \(r["tx0"])")
                    metric("CAN1 RX / TX", "\(r["rx1"]) / \(r["tx1"])")
                    metric("Bridge waits", r.fields["bridgeWait"] ?? "—")
                }
            }.frame(height: 180)
            if let lights = PanelLighting(r) {
                LightingReadout(lights: lights)
            }
            flashLine("dflash", "Data flash")
            flashLine("cflash0", "Code flash 0")
            flashLine("cflash1", "Code flash 1")
            if r["busHeld"] != 0 || r["busWaitTicks"] > 0 || r["gfxBursts"] > 0 {
                HStack(spacing: 14) {
                    if r["busClockStopped"] != 0 {
                        Text("Graphics clock stopped").foregroundColor(.amber)
                    } else {
                        Text(r["busHeld"] != 0 ? "CPU waiting" : "CPU released")
                    }
                    Text("Held ticks \(r["busWaitTicks"])")
                    if r["gfxBursts"] > 0 {
                        Text("Graphics bursts \(r["gfxBursts"])")
                        Text("Waits  CPU \(r["gfxCpuWaits"])  DMA \(r["gfxDmaWaits"])")
                    }
                }.font(.system(size: 11, design: .monospaced)).foregroundColor(.dim)
                 .help("Mapped graphics reads   CPU \(r["gfxCpuReads"])   DMA \(r["gfxDmaReads"])\nWait ticks   CPU \(r["gfxCpuTicks"])   DMA \(r["gfxDmaTicks"])")
            }
            if r["norStatus"] != 0 || r["norPrograms"] + r["norErases"] + r["norIgnored"] > 0
                || r["qspiUnderruns"] + r["qspiRejected"] + r["qspiBusyReads"] > 0 {
                HStack(spacing: 13) {
                    Text("Graphics  " + (r.fields["norPhase"] ?? "Idle"))
                    Text("P / E  \(r["norPrograms"]) / \(r["norErases"])")
                    Text("Ignored  \(r["norIgnored"])")
                    Text("Underruns  \(r["qspiUnderruns"])")
                    Text("Changed bytes  \(r["norChanges"])")
                }.font(.system(size: 11, design: .monospaced)).foregroundColor(.dim)
                 .help("Command status \(r["norStatus"])  ·  Rejected TX words \(r["qspiRejected"])  ·  Reads during a pulse \(r["qspiBusyReads"])")
            }
            if r["qspiOverflow"] != 0 || r["qspiDma"] != 0 {
                Text("QuadSPI  \(r["qspiBytes"]) bytes received    DMA pops \(r["qspiDma"])    Overflows \(r["qspiOverflow"])")
                    .font(.system(size: 11, design: .monospaced))
                    .foregroundColor(r["qspiOverflow"] != 0 ? .amber : .dim)
            }
            if r["sleeps"] > 0 || r["busQuiet"] != 0 {
                HStack(spacing: 18) {
                    Text(r["busQuiet"] != 0 ? "Modules quiet" : "Modules active")
                    Text("Standby entries  \(r["sleeps"])")
                    Text("WKPU  0x" + r.hex("wkpu"))
                    if r.fields["wakeTick"] != nil {
                        Text("Last wake  0x" + r.hex("wakeFlags"))
                    }
                }.font(.system(size: 11, design: .monospaced)).foregroundColor(.dim)
            }
            Text(
                "¹ Distinct addresses. "
                    + (model.coverage == "Unused slots"
                        ? "MAP-01 assumes absent eMIOS and LIN1 filter writes have no effect. Other unknown registers stop."
                        : model.coverage == "Strict"
                            ? "Missing eMIOS slots can trigger a checkstop reset."
                            : "Compatibility discards writes to absent eMIOS slots and returns zero on reads.")
            )
            .font(.system(size: 11)).foregroundColor(.amber)
            HStack(spacing: 10) {
                Text("OBDX FT").font(.system(size: 12, weight: .semibold, design: .monospaced))
                if model.serialPath.isEmpty {
                    Picker("Pins 3/11", selection: $model.pins311) {
                        Text("CAN1").tag(1)
                        Text("CAN0").tag(0)
                    }.frame(width: 150)
                        .help("Wire for DVI protocol 4. The reference IPC uses CAN1 at 500 kb/s. Pins 6/14 stay on CAN1.")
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
                        let wire = r["ftBus"]
                        let speed = r["ftHz"] / 1000
                        let wireSpeed = r["wire\(wire)"] / 1000
                        Text("\(mode)   \(r.fields["ftPins"] ?? "—") → CAN\(wire)   \(speed) kb/s")
                            .foregroundColor(.dim)
                        if speed != wireSpeed {
                            Text("Wire \(wireSpeed) kb/s").foregroundColor(.amber)
                        } else if r["ftMiss"] > 0 {
                            Text("\(r["ftMiss"]) dropped").foregroundColor(.amber)
                                .help("Earlier requests were rejected because their bit rate differed from the wire.")
                        }
                    } else {
                        Text("Pins 3/11 → CAN\(model.pins311)   ·   Waiting for client").foregroundColor(.dim)
                    }
                }
                Spacer()
                Button(model.serialPath.isEmpty ? "Open serial" : "Close serial") { model.togglePort() }
                    .disabled(!model.connected)
            }.font(.system(size: 12))
            Divider()
            HStack(spacing: 8) {
                Text("Virtual CAN").font(.headline)
                Button(model.recorder == nil ? "Record…" : "Stop recording") { model.toggleRecording() }
                    .help(model.recordingLabel)
                if model.recorder != nil {
                    Text("REC   \(r.capturedRows)").font(.caption).foregroundColor(.red)
                } else if let saved = model.savedRecording {
                    Button("Saved \(saved.rows) frames") {
                        NSWorkspace.shared.activateFileViewerSelecting([saved.url])
                    }.buttonStyle(.link).font(.caption).help(saved.url.lastPathComponent)
                } else {
                    Text(
                        "Overruns \(r["over0"]+r["over1"])   ·   Rate mismatches \(r["mismatch0"]+r["mismatch1"])"
                    ).font(.caption).foregroundColor(.dim)
                }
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
            HStack(spacing: 12) {
                Toggle("CAN\(bus) peer ACK", isOn: Binding(
                    get: { r["ack\(bus)"] == 1 },
                    set: { model.acknowledge(bus: bus, enabled: $0) }))
                    .disabled(!model.connected)
                    .help("Acknowledge IPC transmissions on the selected wire. Uncheck to test retries.")
                Toggle("TX fault", isOn: Binding(
                    get: { r["txFault\(bus)"] == 1 },
                    set: { model.transmitFault(bus: bus, enabled: $0) }))
                    .disabled(!model.connected)
                    .help("Simulate a readback error on outgoing IPC frames. Clear to restore normal feedback.")
                if r["busOff\(bus)"] != 0 {
                    Text("Bus-off  \(r["idleGroups\(bus)"])/128")
                        .foregroundColor(.amber)
                        .help(r["manualOff\(bus)"] == 1
                            ? "Automatic recovery is disabled by firmware."
                            : "Counting groups of eleven recessive bits.")
                } else {
                    Text("TEC \(r["tec\(bus)"])  REC \(r["rec\(bus)"])")
                }
                Text("Missed ACK \(r["ackErr\(bus)"])")
                Text("Bit errors \(r["bitErr\(bus)"])")
                Text("FIFO lost \(r["lost\(bus)"])")
                Spacer(minLength: 0)
            }.font(.system(size: 12, design: .monospaced))
            if r["offCount\(bus)"] > 0 {
                HStack(spacing: 18) {
                    Text("Bus-off entries  \(r["offCount\(bus)"])")
                    Text("Idle recovery  \(r["recoveries\(bus)"])")
                    Text("FlexCAN reset  \(r["offResets\(bus)"])")
                    Text("MCU reset  \(r["offMcuResets\(bus)"])")
                }.font(.system(size: 11, design: .monospaced)).foregroundColor(.dim)
            }
            TrafficTable(rows: visible).frame(height: 162)
            HStack {
                Picker("Wire", selection: $bus) {
                    Text("CAN0").tag(0)
                    Text("CAN1").tag(1)
                }.labelsHidden().frame(width: 85)
                    .help("Manual frames and CAN fault controls only. The serial adapter follows its own pin routing.")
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
}

// Only build visible cells when the trace changes. Avoid rebuilding SwiftUI
// text labels for every sampled register or every rendered LCD frame.
private struct TrafficTable: NSViewRepresentable {
    let rows: [String]
    final class Source: NSObject, NSTableViewDataSource, NSTableViewDelegate {
        var current = [String]()
        var parsed = [[String]]()
        func numberOfRows(in tableView: NSTableView) -> Int { parsed.count }
        func tableView(_ table: NSTableView, viewFor column: NSTableColumn?, row: Int) -> NSView? {
            guard let column, let idx = Int(column.identifier.rawValue), row < parsed.count else {
                return nil
            }
            let cells = parsed[row]
            let view =
                (table.makeView(withIdentifier: column.identifier, owner: nil) as? NSTextField)
                ?? NSTextField(labelWithString: "")
            view.identifier = column.identifier
            view.font = NSFont.monospacedSystemFont(ofSize: 11.5, weight: .regular)
            view.textColor =
                cells[7] == "RateMismatch" || cells[7] == "Overrun"
                ? .systemOrange : cells[2] == "IPC" ? .systemTeal : .labelColor
            view.stringValue = idx == 8 && cells[idx] == "-1" ? "—" : cells[idx]
            return view
        }
    }
    func makeCoordinator() -> Source { Source() }
    func makeNSView(context: Context) -> NSScrollView {
        let scroll = NSScrollView()
        let table = NSTableView()
        table.usesAlternatingRowBackgroundColors = true
        table.style = .plain
        table.rowHeight = 18
        table.columnAutoresizingStyle = .lastColumnOnlyAutoresizingStyle
        table.intercellSpacing = NSSize(width: 5, height: 2)
        let labels = ["End tick", "Bus", "Source", "ID", "Type", "DLC", "Data", "Outcome", "MB"]
        let widths: [CGFloat] = [100, 35, 74, 83, 44, 39, 152, 112, 40]
        for i in [0, 1, 2, 3, 4, 5, 6, 8, 7] {
            let column = NSTableColumn(identifier: NSUserInterfaceItemIdentifier(String(i)))
            column.title = labels[i]
            column.width = widths[i]
            table.addTableColumn(column)
        }
        table.delegate = context.coordinator
        table.dataSource = context.coordinator
        scroll.hasVerticalScroller = true
        scroll.hasHorizontalScroller = true
        scroll.autohidesScrollers = true
        scroll.documentView = table
        return scroll
    }
    func updateNSView(_ scroll: NSScrollView, context: Context) {
        let source = context.coordinator
        guard source.current != rows else { return }
        source.current = rows
        source.parsed = rows.map { $0.split(separator: " ").map(String.init) }.filter { $0.count == 9 }
        (scroll.documentView as? NSTableView)?.reloadData()
    }
}
