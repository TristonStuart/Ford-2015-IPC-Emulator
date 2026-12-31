import AppKit
import SwiftUI

struct ProfileEditor: View {
    @ObservedObject var model: Workbench
    @State var selection: Profile
    @State private var message = ""
    @StateObject private var check = InputCheck()
    @State private var checking = false
    @State var advanced = false
    @State var guide = false
    @State private var applying = false
    func file(_ title: String, _ key: WritableKeyPath<Profile, String>, _ hint: String) -> some View {
        let path = selection[keyPath: key]
        let isEEPROM = key == \.eeprom
        let example = isEEPROM && selection.memory == .gtExample
        let display = example ? "GT example  ·  4.3 mi" : (path.isEmpty ? hint : URL(fileURLWithPath: path).lastPathComponent)
        return HStack(spacing: 11) {
            Text(title).fontWeight(.medium).frame(width: 104, alignment: .leading)
            Text(display)
                .font(.system(size: 12, design: .monospaced)).foregroundColor(
                    example ? .signal : (path.isEmpty ? .secondary : .primary)
                )
                .lineLimit(1).truncationMode(.middle).frame(maxWidth: .infinity, alignment: .leading)
                .help(example ? "Built-in synthetic chip. No file is needed." : path)
            if isEEPROM && !example {
                Button("GT example") { selection.useGTExample() }
                    .help("Use the built-in synthetic GT chip instead of a file. Applied inputs stay read-only.")
            }
            Button("Choose…") {
                let dialog = NSOpenPanel()
                dialog.title = "Choose " + title
                dialog.canChooseDirectories = false
                dialog.allowsMultipleSelection = false
                if dialog.runModal() == .OK, let url = dialog.url {
                    if isEEPROM { selection.setEEPROMFile(url.path) }
                    else {
                        selection[keyPath: key] = url.path
                        selection.naming = ""
                    }
                }
            }
            Button {
                if isEEPROM { selection.setEEPROMFile("") }
                else {
                    selection[keyPath: key] = ""
                    selection.naming = ""
                }
            } label: {
                Image(systemName: "xmark.circle.fill")
            }.buttonStyle(.plain).foregroundColor(.secondary).disabled(path.isEmpty && !example)
                .accessibilityLabel("Clear " + title)
        }.frame(height: 30)
    }
    func save() {
        let p = NSSavePanel()
        p.nameFieldStringValue = "Mustang.ipcprofile"
        guard p.runModal() == .OK, let url = p.url else { return }
        guard !selection.containsInput(url), !model.profile.containsInput(url) else {
            message = "Choose a profile destination separate from the input files."
            return
        }
        do {
            let encoder = JSONEncoder()
            encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
            try encoder.encode(selection).write(to: url, options: .atomic)
        } catch { message = error.localizedDescription }
    }
    func open() {
        let p = NSOpenPanel()
        p.title = "Choose a local .ipcprofile"
        if p.runModal() == .OK, let url = p.url {
            do {
                selection = try JSONDecoder().decode(Profile.self, from: Data(contentsOf: url))
                advanced = selection.timingIssue != nil
                guide = false
                message = ""
            } catch { message = "Could not read this profile." }
        }
    }
    var modelNote: String {
        switch selection.coverage {
        case .compatible:
            return
                "Counts unsupported accesses and continues through absent eMIOS slots. Hardware behavior remains unverified."
        case .slots:
            return
                "Experimental. Discards only absent eMIOS and LIN1 filter writes. Other model gaps still stop execution. See MAP-01."
        case .strict:
            return
                "Delivers modeled bus errors to the CPU and stops at unknown registers. Some FR33 images encounter a repeating checkstop reset."
        }
    }
    private func checkFiles(apply: Bool) {
        guard let app = Bundle.main.executableURL else { return }
        applying = apply
        check.run(selection, executable: app.deletingLastPathComponent().appendingPathComponent("full_emulator"))
        checking = true
    }
    var body: some View {
        Group {
            if guide {
                StartGuide(pick: { path in
                    selection.boot = path
                    advanced = false
                    guide = false
                }, message: message, open: open, cancel: { model.selection = false })
            } else {
                editor
            }
        }.sheet(isPresented: $checking) {
            InputCheckView(check: check, selection: selection, confirm: applying ? {
                checking = false
                model.load(selection)
            } : nil)
        }
    }
    private var editor: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                Text("Firmware profile").font(.title2.weight(.semibold))
                Spacer()
                Button("Guide") { guide = true }
                Button("Check inputs") { checkFiles(apply: false) }.disabled(!selection.complete)
                Button("Open profile…", action: open)
                Button("Save as…", action: save)
            }
            Divider()
            Picker("Boot path", selection: $selection.boot) {
                ForEach(Profile.Boot.allCases, id: \.self) { Text($0.rawValue).tag($0) }
            }.pickerStyle(.segmented)
            if selection.boot != .pattern {
                Text(selection.boot == .reset
                     ? "The PBL decides whether to start the application. A blank display can be normal."
                     : "The PBL is omitted. For the tested AK/RJ menu, explicitly select Unused slots below.")
                    .font(.callout).foregroundColor(.dim).fixedSize(horizontal: false, vertical: true)
                HStack {
                    Text(advanced ? "Timing and buses" : "Image files").font(.headline)
                    if !advanced {
                        Text(selection.timingMode.label).font(.caption).foregroundColor(.dim)
                        if selection.hasLog {
                            Text(selection.replayOnly ? "Log input" : "Log + generated")
                                .font(.caption).foregroundColor(.signal)
                        }
                    }
                    Spacer()
                    if !advanced { FordFilesButton() }
                    Button(advanced ? "Show image files" : "Timing and buses…") { advanced.toggle() }
                }
                if advanced {
                    TimingSettings(profile: $selection)
                } else {
                    VStack(spacing: 4) {
                        if selection.boot == .reset { file("Primary loader", \.pbl, "Required   ·   BIN, VBF or ZIP") }
                        file(
                            "Application", \.exe,
                            selection.boot == .reset
                                ? "Optional   ·   BIN, VBF or ZIP" : "Required   ·   BIN, VBF or ZIP")
                        file("Graphics", \.graphics, "BIN, VBF or ZIP")
                        file("Data flash", \.flash, "Optional 64 KiB dump")
                        file("MCU boot ROM", \.romPath, "Optional 8 KiB ROM or 16 KiB window")
                        file("EEPROM", \.eeprom, "Optional BIN, AB or ABT")
                        if selection.memory == .gtExample {
                            Text("Synthetic GT settings, Purple lighting and sample driving history. No VIN.")
                                .font(.callout).foregroundColor(.dim)
                                .frame(maxWidth: .infinity, alignment: .leading)
                        } else {
                            Picker("EEPROM format", selection: $selection.memory) {
                                ForEach(Profile.Memory.allCases.filter { $0 != .gtExample }, id: \.self) {
                                    Text($0.rawValue).tag($0)
                                }
                            }.disabled(selection.eeprom.isEmpty).frame(maxWidth: .infinity, alignment: .leading)
                        }
                    }
                    if selection.memory == .asBuilt && !selection.eeprom.isEmpty {
                        Text("As-Built fills six option blocks. Other EEPROM words start erased.")
                            .foregroundColor(.amber)
                    }
                }
                Divider()
                Picker("Hardware model", selection: $selection.coverage) {
                    ForEach(Profile.Coverage.allCases, id: \.self) { mode in Text(mode.rawValue).tag(mode) }
                }.pickerStyle(.segmented)
                Text(modelNote)
                    .foregroundColor(selection.coverage == .strict ? .dim : .amber)
                    .fixedSize(horizontal: false, vertical: true)

            } else {
                Text(
                    "Runs the bundled test program through the VLE processor and display controller. After Apply, press the ignition button to see color bars."
                )
                .foregroundColor(.dim).fixedSize(horizontal: false, vertical: true)
            }
            if !message.isEmpty { Text(message).foregroundColor(.amber) }
            if model.connected {
                Text("Applying changes closes this session and clears its in-memory checkpoint.")
                    .foregroundColor(.amber)
            }
            Divider()
            HStack {
                Text("Profile files contain local paths. Inputs are read-only.").font(.caption)
                    .foregroundColor(.secondary)
                Spacer()
                Button("Cancel") { model.selection = false }.keyboardShortcut(.cancelAction)
                Button(selection.boot == .pattern ? "Apply" : "Review inputs…") {
                    if selection.boot == .pattern { model.load(selection) }
                    else { checkFiles(apply: true) }
                }.keyboardShortcut(.defaultAction).disabled(!selection.complete)
            }
        }.padding(23).frame(width: 610).background(Color.panel).preferredColorScheme(.dark)
    }
}

private struct SignalGroup<Content: View>: View {
    let title: String
    let subtitle: String
    var active: Binding<Bool>
    @ViewBuilder let content: () -> Content
    var body: some View {
        VStack(alignment: .leading, spacing: 11) {
            HStack {
                Text(title).font(.system(size: 15, weight: .bold, design: .monospaced))
                Text(subtitle).foregroundColor(.dim).font(.system(size: 12))
                Spacer()
                Toggle(active.wrappedValue ? "Online" : "Offline", isOn: active).toggleStyle(.switch)
                    .controlSize(.small)
            }
            Divider()
            content().disabled(!active.wrappedValue)
        }.frame(maxWidth: .infinity, alignment: .topLeading).padding(.vertical, 6)
    }
}
struct SignalsView: View {
    @ObservedObject var model: Workbench
    private func bool(_ key: String) -> Binding<Bool> {
        Binding(get: { model.inputs.values[key] == 1 }, set: { model.set(key, $0 ? 1 : 0) })
    }
    private func value(_ key: String) -> Binding<Int> {
        Binding(get: { model.inputs.values[key, default: 0] }, set: { model.set(key, $0) })
    }
    func slider(
        _ label: String, _ key: String, _ range: ClosedRange<Double>, _ step: Double = 1, _ unit: String = "",
        _ scale: Double = 1
    ) -> some View {
        let number = Double(model.inputs.values[key, default: 0])
        let text =
            scale == 1 ? String(Int(number)) : String(format: scale == 10 ? "%.1f" : "%.2f", number / scale)
        return HStack(spacing: 9) {
            Text(label).frame(width: 96, alignment: .leading)
            Slider(
                value: Binding(
                    get: { Double(model.inputs.values[key, default: 0]) },
                    set: { model.set(key, Int(($0 / step).rounded() * step)) }), in: range
            )
            .controlSize(.small).accessibilityLabel(label)
            Text(text + " " + unit).font(.system(size: 12, weight: .medium, design: .monospaced)).frame(
                width: 80, alignment: .trailing)
        }.frame(height: 22)
    }
    func flags(_ items: [(String, String)]) -> some View {
        LazyVGrid(
            columns: [
                GridItem(.flexible(), alignment: .leading), GridItem(.flexible(), alignment: .leading),
            ], spacing: 11
        ) {
            ForEach(items, id: \.0) { item in Toggle(item.1, isOn: bool(item.0)) }
        }.frame(maxWidth: .infinity, alignment: .leading)
    }
    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: model.signalPage == .modules ? 14 : 8) {
                HStack {
                    Text("Virtual vehicle").font(.title2.weight(.semibold))
                    Text("CAN1").font(.system(size: 12, design: .monospaced)).foregroundColor(.dim)
                    Picker("Signal view", selection: $model.signalPage) {
                        ForEach(SignalPage.allCases, id: \.self) { Text($0.rawValue).tag($0) }
                    }.labelsHidden().pickerStyle(.segmented).frame(width: 235)
                    Spacer()
                    Text(model.inputs.power.rawValue).foregroundColor(.dim)
                    Button(
                        model.inputs.power == .off
                            ? "Power on" : model.inputs.power == .on ? "Start engine" : "Switch off"
                    ) { model.power() }
                    Button("Restore defaults") {
                        model.selectPanelMode(.auto)
                        for (name, defaultValue) in Inputs().values { model.set(name, defaultValue) }
                        model.updateSensors { $0 = SensorInputs() }
                        model.inputs.drive = DriveSettings()
                    }
                }
                Divider()
                switch model.signalPage {
                case .modules: modules
                case .sensors: SensorsView(model: model)
                case .drive: DriveView(model: model)
                }
            }.padding(.horizontal, 30).padding(.vertical, model.signalPage == .modules ? 20 : 12)
        }.frame(maxWidth: .infinity, maxHeight: .infinity).background(Color.panel).font(.system(size: 13))
            .tint(.signal)
    }

    @ViewBuilder private var modules: some View {
        HStack(spacing: 12) {
            Picker("Send after key-off", selection: value("quietAfter")) {
                Text("Stop immediately").tag(0)
                Text("5 seconds").tag(5000)
                Text("10 seconds").tag(10000)
                Text("30 seconds").tag(30000)
                Text("Always").tag(-1)
            }.fixedSize()
            Text("Virtual modules only. Body inputs can restart traffic.")
                .font(.caption).foregroundColor(.dim)
        }
        HStack(alignment: .top, spacing: 26) {
            VStack(alignment: .leading, spacing: 19) {
                SignalGroup(title: "PCM", subtitle: "Powertrain", active: bool("pcm")) {
                    slider("Engine speed", "rpm", 0...9000, 50, "RPM")
                    slider("Road speed", "speed", 0...200, 1, "mph")
                    slider("Coolant", "coolant", -30...135, 1, "°C")
                    slider("Intake", "intake", -20...90, 1, "°C")
                    slider("Air / fuel", "afr", 100...200, 1, "", 10)
                    slider("Consumption", "consumption", 10...300, 5, "L/100", 10)
                    Picker("Selector", selection: value("selector")) {
                        Text("Auto").tag(-1)
                        ForEach(0..<5, id: \.self) { Text(["P", "R", "N", "D", "S"][$0]).tag($0) }
                    }.pickerStyle(.segmented)
                    flags([
                        ("mil", "Check engine"), ("readiness", "Readiness pending"),
                        ("stability", "Stability off"), ("pedal", "Brake pedal"),
                    ])
                    if model.inputs.power != .running {
                        Text("RPM request applies after engine start.").font(.caption)
                            .foregroundColor(.dim)
                    }
                }
                SignalGroup(title: "ABS", subtitle: "Brakes and dynamics", active: bool("abs")) {
                    slider("Lateral", "lat", -150...150, 1, "g", 100)
                    slider("Longitudinal", "lon", -150...150, 1, "g", 100)
                    flags([
                        ("parkbrake", "Parking brake"), ("absfault", "ABS fault"),
                        ("brake", "Brake warning"), ("slip", "Wheel slip"), ("high", "High beams"),
                    ])
                }
            }
            Divider()
            VStack(alignment: .leading, spacing: 19) {
                SignalGroup(title: "BCM", subtitle: "Body and lighting", active: bool("bcm")) {
                    PanelControls(model: model)
                    Picker("Indicators", selection: value("turn")) {
                        Text("Off").tag(0)
                        Text("Left").tag(1)
                        Text("Right").tag(2)
                        Text("Hazard").tag(3)
                    }.pickerStyle(.segmented)
                    flags([
                        ("parking", "Parking lights"), ("fog", "Fog lights"),
                        ("driver", "Driver door"), ("passenger", "Passenger door"),
                        ("hood", "Hood open"), ("charging", "Charging"),
                        ("holdDimmer", "Hold dimmer at key-off"),
                    ])
                    Divider()
                    Text("Tire pressure").fontWeight(.medium)
                    slider("Left front", "lf", 70...350, 1, "kPa")
                    slider("Right front", "rf", 70...350, 1, "kPa")
                    slider("Left rear", "lr", 70...350, 1, "kPa")
                    slider("Right rear", "rr", 70...350, 1, "kPa")
                }
                SignalGroup(title: "RCM", subtitle: "Restraints", active: bool("rcm")) {
                    flags([("belt", "Belt fastened"), ("airbag", "Airbag fault")])
                }
                SignalGroup(title: "SCCM", subtitle: "Steering wheel", active: bool("sccm")) {
                    HStack {
                        ForEach(["left", "up", "ok", "down", "right"], id: \.self) { k in
                            Button(k == "ok" ? "OK" : k.capitalized) { model.tap(k) }.disabled(
                                !model.canDrive)
                        }
                    }
                }
            }
        }
    }
}
