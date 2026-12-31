import AppKit
import SwiftUI

extension Color {
    static let panel = Color(red: 0.118, green: 0.127, blue: 0.144)
    static let edge = Color.white.opacity(0.12)
    static let dim = Color(red: 0.69, green: 0.72, blue: 0.76)
    static let signal = Color(red: 0.32, green: 0.71, blue: 1.0)
    static let amber = Color(red: 1.0, green: 0.71, blue: 0.27)
    static let graphite = Color(red: 0.055, green: 0.061, blue: 0.074)
}

struct ControlIcon: View {
    let symbol: String
    let label: String
    let action: () -> Void
    @State private var over = false
    var body: some View {
        Button(action: action) {
            Image(systemName: symbol).font(.system(size: 15, weight: .medium))
                .frame(width: 31, height: 29)
                .background(over ? Color.white.opacity(0.11) : .clear, in: RoundedRectangle(cornerRadius: 4))
                .contentShape(Rectangle())
        }.buttonStyle(.plain).onHover { over = $0 }.help(label).accessibilityLabel(label)
    }
}

struct IgnitionButton: View {
    let power: Power
    let test: Bool
    var replay = false
    let action: () -> Void
    var body: some View {
        Button(action: action) {
            ZStack {
                Circle().fill(Color.black).frame(width: 88, height: 88)
                Circle().fill(
                    AngularGradient(
                        colors: [.gray, .white, .gray, .black, .gray, .white, .gray, .white, .gray],
                        center: .center)
                )
                .frame(width: 84, height: 84)
                Circle().fill(
                    LinearGradient(colors: [.black, Color(white: 0.28)], startPoint: .top, endPoint: .bottom)
                )
                .frame(width: 77, height: 77)
                Circle().fill(
                    LinearGradient(
                        colors: [Color(white: 0.24), Color(white: 0.10), Color(white: 0.07)],
                        startPoint: .topLeading, endPoint: .bottomTrailing)
                )
                .frame(width: 70, height: 70)
                .overlay(Circle().stroke(Color.white.opacity(0.22), lineWidth: 0.8))
                VStack(spacing: 1) {
                    RoundedRectangle(cornerRadius: 1.5)
                        .fill(power == .off ? Color(white: 0.09) : power == .on ? Color.amber : Color.green)
                        .shadow(color: power == .off ? .clear : power == .on ? .orange : .green, radius: 3)
                        .frame(width: 17, height: 3).padding(.bottom, 4)
                    Text(replay ? "LOG" : test ? "DISPLAY" : "ENGINE").font(.system(size: 8, weight: .semibold)).tracking(0.6)
                    Text("START").font(.system(size: 12, weight: .bold))
                    Rectangle().fill(Color.white.opacity(0.65)).frame(width: 35, height: 0.7)
                    Text("STOP").font(.system(size: 11, weight: .bold))
                }.foregroundColor(power == .off ? Color(white: 0.86) : .white).offset(y: -1)
            }.contentShape(Circle())
        }.buttonStyle(.plain).help("Cycle ignition   ⌘↩").accessibilityLabel("Engine start stop")
    }
}

struct WheelPad: View {
    @ObservedObject var model: Workbench
    func key(_ name: String) -> some View {
        Button {
            model.tap(name)
        } label: {
            Group {
                if name == "ok" {
                    Text("OK").font(.system(size: 12, weight: .bold))
                } else {
                    Image(systemName: "chevron." + name).font(.system(size: 12, weight: .bold))
                }
            }.frame(width: 42, height: 26)
                .background(
                    LinearGradient(
                        colors: [Color(white: 0.24), Color(white: 0.13)], startPoint: .top, endPoint: .bottom),
                    in: RoundedRectangle(cornerRadius: 5)
                )
                .overlay(
                    RoundedRectangle(cornerRadius: 5).stroke(
                        model.key == name ? Color.signal : Color.white.opacity(0.17), lineWidth: 1)
                )
                .shadow(color: .black, radius: 1, y: 1)
        }.buttonStyle(.plain).accessibilityLabel(name).help(
            name == "ok" ? "OK   Return" : name.capitalized + " arrow")
    }
    var body: some View {
        VStack(spacing: 3) {
            key("up")
            HStack(spacing: 3) {
                key("left")
                key("ok")
                key("right")
            }
            key("down")
        }.disabled(!model.canDrive)
    }
}

struct Shell: View {
    @ObservedObject var model: Workbench
    @State var hovered: Int?
    let tabs = [
        ("gauge.with.dots.needle.50percent", "Cluster"), ("display", "Display"),
        ("slider.horizontal.3", "Signals"),
    ]
    var body: some View {
        VStack(spacing: 0) {
            toolbar
            Rectangle().fill(Color.edge).frame(height: 1)
            if model.waitingForFiles {
                HStack {
                    ProgressView().controlSize(.small)
                    Text(
                        "Waiting for firmware files. Check for a macOS file-access prompt or select the files again."
                    )
                    Spacer()
                    Button("Choose files…") {
                        model.disconnect()
                        model.selection = true
                    }
                    Button("Cancel") { model.disconnect() }
                }.padding(.horizontal, 16).frame(height: 39)
            } else if let error = model.reading.error {
                notice(model.phase.rawValue + "  ·  " + error)
            } else if let stopped = model.reading.fields["stopped"] {
                HStack {
                    Image(systemName: "pause.circle.fill").foregroundColor(.signal)
                    Text("Stopped at " + stopped + "    PC 0x" + model.reading.hex("pc"))
                        .font(.system(size: 12, design: .monospaced))
                    Spacer()
                    Button("Processor   ⌘B") { model.processorPanel = true }
                    Button("Resume") { model.paused = false }
                }.padding(.horizontal, 15).frame(height: 34)
            } else if model.reading["invalidPWM"] > 0 {
                notice("Invalid active PWM period. Affected counters are held. See EMIOS-06.")
            } else if model.phase == .loader || model.phase == .noDisplay || model.phase == .resets {
                notice(model.phase.rawValue + "   ·   " + model.profile.boot.rawValue)
            } else if model.phase == .checkstop {
                notice(
                    "Checkstop reset at 0x" + model.reading.hex("stopAddress") + "   ·   "
                        + String(model.reading["stops"]) + " events   ·   " + model.coverage)
            }
            switch model.page {
            case 1: lcd
            case 2:
                if model.profile.replayOnly { PlaybackPanel(model: model) }
                else { SignalsView(model: model) }
            default: panel
            }
            footer
        }.frame(minWidth: 930, minHeight: 610)
            .background(Color.graphite)
            .preferredColorScheme(.dark)
            .sheet(isPresented: $model.selection) { ProfileEditor(model: model, selection: model.profile, guide: !model.profile.complete) }
            .sheet(isPresented: $model.fordFiles) { FordFilesGuide() }
            .sheet(item: $model.diagnostics) { DiagnosticView(snapshot: $0) }
            .sheet(isPresented: $model.monitor) { Inspector(model: model, log: model.log) }
            .sheet(isPresented: $model.processorPanel) { ProcessorView(model: model) }
            .alert(
                "Emulator session",
                isPresented: Binding(get: { model.fault != nil }, set: { if !$0 { model.fault = nil } })
            ) {
                Button("Review files") { model.selection = true }
                Button("Dismiss", role: .cancel) {}
            } message: {
                Text(model.fault ?? "")
            }
    }
    func notice(_ message: String) -> some View {
        HStack(spacing: 10) {
            Image(systemName: "exclamationmark.triangle.fill").foregroundColor(.amber)
            Text(message).font(.system(size: 12, weight: .medium, design: .monospaced)).lineLimit(1)
            Spacer()
            Button("Diagnostics…") { model.diagnostics = model.diagnosticSnapshot() }
            Button("Firmware…") {
                model.paused = true
                model.selection = true
            }
            Button("Pause") { model.paused = true }.disabled(model.paused)
        }.padding(.horizontal, 18).frame(height: 38).background(Color.orange.opacity(0.1))
    }
    var toolbar: some View {
        HStack(spacing: 0) {
            Button {
                model.selection = true
            } label: {
                HStack(spacing: 9) {
                    Image(systemName: "folder").font(.system(size: 16)).foregroundColor(.signal)
                    Text(model.profile.label).font(.system(size: 13, weight: .medium)).lineLimit(1)
                        .truncationMode(.middle)
                    Image(systemName: "chevron.down").font(.system(size: 9)).foregroundColor(.dim)
                }.contentShape(Rectangle())
            }.buttonStyle(.plain).frame(maxWidth: .infinity, alignment: .leading).help(
                "Open firmware profile   ⌘O")
            ForEach(0..<3, id: \.self) { index in
                Button {
                    model.page = index
                } label: {
                    VStack(spacing: 0) {
                        HStack(spacing: 7) {
                            Image(systemName: tabs[index].0)
                            Text(tabs[index].1).fontWeight(.medium)
                        }.font(.system(size: 13)).frame(width: 106, height: 43)
                            .foregroundColor(model.page == index ? .white : .dim)
                        Rectangle().fill(model.page == index ? Color.signal : .clear).frame(height: 2)
                    }.frame(width: 106).background(
                        hovered == index || model.page == index ? Color.white.opacity(0.05) : .clear
                    )
                    .contentShape(Rectangle())
                }.buttonStyle(.plain).onHover { hovered = $0 ? index : nil }.help(
                    tabs[index].1 + "   ⌘" + String(index + 1))
            }
            HStack(spacing: 2) {
                Spacer(minLength: 7)
                ControlIcon(
                    symbol: model.paused ? "play.fill" : "pause.fill",
                    label: model.paused ? "Resume   ⌘P" : "Pause   ⌘P"
                ) { model.paused.toggle() }.disabled(!model.connected)
                ControlIcon(symbol: "arrow.counterclockwise", label: "Reset controller   ⌘R") {
                    model.reset()
                }.disabled(!model.connected)
                Picker("Speed", selection: $model.speed) {
                    Text("¼×").tag(0.25)
                    Text("½×").tag(0.5)
                    Text("1×").tag(1.0)
                    Text("2×").tag(2.0)
                    Text("Max").tag(0.0)
                }.labelsHidden().frame(width: 63).help("Playback speed")
                Divider().frame(height: 20).padding(.horizontal, 7)
                ControlIcon(symbol: model.recorder == nil ? "record.circle" : "stop.circle.fill",
                            label: model.recordingLabel) { model.toggleRecording() }
                    .foregroundColor(model.recorder == nil ? .primary : .red)
                ControlIcon(symbol: "waveform.path.ecg", label: "Hardware and CAN   ⌘D") {
                    model.monitor = true
                }
                ControlIcon(symbol: "camera", label: "Save LCD image   ⌘S") { model.exportLCD() }.disabled(
                    model.reading.image == nil)
            }.frame(maxWidth: .infinity)
        }.padding(.horizontal, 16).frame(height: 45).background(Color.panel)
    }
    var panel: some View {
        VStack(spacing: 0) {
            Cluster(sample: model.reading, gt350: model.gt350, lit: model.inputs.power != .off)
                .padding(.horizontal, 14).frame(maxWidth: .infinity, maxHeight: .infinity)
            ZStack {
                HStack {
                    VStack(alignment: .leading, spacing: 8) {
                        Text("DIAL FACE").font(.system(size: 10, weight: .semibold)).tracking(1.2)
                            .foregroundColor(.dim)
                        Picker("Face", selection: $model.gt350) {
                            Text("GT").tag(false)
                            Text("GT350").tag(true)
                        }.labelsHidden().pickerStyle(.segmented).frame(width: 152).help(
                            "Printed scales only. Firmware and motor angles stay unchanged.")
                        Text(model.gt350 ? "9,000 RPM   /   200 MPH" : "8,000 RPM   /   160 MPH")
                            .font(.system(size: 11, design: .monospaced)).foregroundColor(.dim)
                    }
                    if model.profile.boot != .pattern {
                        MyColorControl(model: model).padding(.leading, 14)
                    }
                    Spacer()
                    VStack(alignment: .trailing, spacing: 5) {
                        Text(model.profile.replayOnly ? "CAN recording" :
                             model.profile.boot == .pattern ? "LCD self-test" : model.inputs.power.rawValue)
                            .font(.system(size: 16, weight: .medium))
                        Text(hint).font(.system(size: 12)).foregroundColor(.dim)
                    }.padding(.trailing, 10)
                    IgnitionButton(
                        power: model.inputs.power, test: model.profile.boot == .pattern,
                        replay: model.profile.replayOnly, action: model.power)
                }
                if model.profile.replayOnly {
                    ReplayProgress(state: model.reading, name: model.profile.logName).frame(width: 218)
                } else { WheelPad(model: model) }
            }.frame(height: 96).padding(.horizontal, 34).padding(.bottom, 14)
        }.background(
            LinearGradient(
                colors: [Color(white: 0.042), .black, Color(red: 0.063, green: 0.071, blue: 0.083)],
                startPoint: .top, endPoint: .bottom))
    }
    var hint: String {
        if !model.profile.complete { return "Select firmware to start" }
        if model.profile.replayOnly { return model.connected ? "Press to end session" : "Press to play" }
        if model.profile.boot == .pattern { return model.connected ? "Press to stop" : "Press to start" }
        switch model.inputs.power {
        case .off: return model.reading["standby"] != 0 ? "IPC asleep · Press for power" : "Press for power"
        case .on: return "Press to start engine"
        case .running: return "Press to switch off"
        }
    }
    var lcd: some View {
        ZStack {
            Color.black
            if let image = model.reading.image {
                Image(decorative: image, scale: 1).resizable().interpolation(.high).aspectRatio(
                    contentMode: .fit)
            } else if !model.connected {
                Button(model.profile.replayOnly ? "Play CAN recording" : "Switch on ignition") { model.power() }.controlSize(.large)
            }
        }.frame(maxWidth: .infinity, maxHeight: .infinity)
    }
    var footer: some View {
        let r = model.reading
        return HStack(spacing: 12) {
            Circle().fill(
                !model.connected
                    ? Color.gray
                    : model.hardwareGap ? Color.orange : model.paused ? Color.yellow : Color.green
            ).frame(width: 7, height: 7)
            Text(
                !model.connected
                    ? "Off"
                    : model.reading.error != nil
                        ? "Stopped" : model.paused ? "Paused" : r["standby"] != 0 ? "IPC standby"
                        : model.profile.replayOnly ? "Log session" : model.inputs.power.rawValue)
            Divider().frame(height: 13)
            if model.recorder != nil {
                Text(model.connected ? "REC" : "Armed").foregroundColor(.red)
                    .help(model.recordingLabel)
            }
            Text(model.coverage).foregroundColor(model.coverage == "Strict" ? .dim : .amber)
            if model.connected {
                Text("CAN1  \(r["hz1"]/1000) kb/s")
                Text("RX \(r["rx1"])   TX \(r["tx1"])")
                if r["assumed"] > 0 {
                    Button("Slots \(r["assumed"])") { model.monitor = true }.buttonStyle(.plain)
                        .foregroundColor(.amber).help(
                            "Distinct addresses with assumed write acknowledgements (MAP-01)")
                }
                if r["disputed"] > 0 || r["unknown"] > 0 {
                    Button("MMIO \(r["unknown"])  ·  Bus \(r["disputed"])") { model.monitor = true }
                        .buttonStyle(.plain).foregroundColor(.amber).help(
                            "Distinct unmodeled and transfer-error addresses")
                }
            }
            Spacer()
            if !model.connected {
                Text("Wheel   ↑  ↓  ←  →     OK   ↩").foregroundColor(.dim)
            } else {
                Text("PC  \(r.hex("pc"))")
                Text(String(format: "%.2f s", r.ms / 1000))
                Text(String(format: "%.2f×", model.paused ? 0 : model.actual)).frame(
                    width: 45, alignment: .trailing)
            }
        }.font(.system(size: 11, weight: .regular, design: .monospaced)).lineLimit(1).foregroundColor(.dim)
            .padding(.horizontal, 16).frame(height: 27).background(Color.panel).overlay(alignment: .top) {
                Rectangle().fill(Color.edge).frame(height: 1)
            }
    }
}
