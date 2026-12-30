import SwiftUI

enum SignalPage: String, CaseIterable {
    case modules = "Modules"
    case sensors = "Sensors"
    case drive = "Drive"
}

/// Editing a preset prepares a request. Only Run sends it to the virtual car.
struct DriveSettings: Equatable {
    var target = 65
    var rpm = 5800
    var tenths = 65
    var brake = false

    static let acceleration = DriveSettings()
    static let cruise = DriveSettings(target: 70, rpm: 4800, tenths: 64)
    static let stopping = DriveSettings(target: 0, rpm: 850, tenths: 40, brake: true)

    static func centikph(_ mph: Int) -> Int { Int((Double(mph) * 160.9344).rounded()) }
    static func mph(_ centikph: Int) -> Int { Int((Double(centikph) / 160.9344).rounded()) }
    var command: String {
        "ramp \(Self.centikph(target)) \(rpm) \(tenths * 100)" + (brake ? " brake" : "")
    }
}

struct DriveView: View {
    @ObservedObject var model: Workbench
    private var r: Reading { model.reading }
    private var active: Bool { r["rampLeft"] > 0 }
    private var linked: Bool { model.inputs.values["ground", default: -1] < 0 }
    private func on(_ key: String) -> Binding<Bool> {
        Binding(get: { model.inputs.values[key] == 1 }, set: { model.set(key, $0 ? 1 : 0) })
    }
    private func edit(_ name: String, _ value: Binding<Int>, _ range: ClosedRange<Int>, step: Int,
                      units: String, scale: Double = 1, readout: String? = nil) -> some View {
        let display = scale == 1 ? String(value.wrappedValue)
            : String(format: "%.1f", Double(value.wrappedValue) / scale)
        return HStack(spacing: 8) {
            Text(name).frame(width: 95, alignment: .leading)
            Slider(value: Binding(get: { Double(value.wrappedValue) },
                set: { raw in
                    let rounded = Int((raw / Double(step)).rounded()) * step
                    let next = min(range.upperBound, max(range.lowerBound, rounded))
                    if value.wrappedValue != next { value.wrappedValue = next }
                }), in: Double(range.lowerBound)...Double(range.upperBound))
                .accessibilityLabel(name).controlSize(.small)
            Text((readout ?? display) + " " + units).font(.system(size: 12, design: .monospaced))
                .frame(width: 76, alignment: .trailing)
            Stepper(name, value: value, in: range, step: step).labelsHidden().controlSize(.small)
        }.frame(height: 22)
    }
    private func label(_ title: String, _ value: String) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(title).font(.caption).foregroundColor(.dim)
            Text(value).font(.system(size: 17, weight: .medium, design: .monospaced))
                .foregroundColor(.signal)
        }.frame(maxWidth: .infinity, alignment: .leading)
    }
    private var motion: some View {
        VStack(alignment: .leading, spacing: 11) {
            HStack {
                Text("Drive ramp").font(.headline)
                Spacer()
                Text(active ? String(format: "%.2f s left", Double(r["rampLeft"]) / 1000)
                    : model.inputs.power == .running ? "Ready" : "Start the engine to run")
                    .font(.callout.monospacedDigit()).foregroundColor(active ? .signal : .dim)
            }
            HStack {
                Button("To 65 mph") { model.inputs.drive = .acceleration }
                Button("To 70 mph") { model.inputs.drive = .cruise }
                Button("Brake to rest") { model.inputs.drive = .stopping }
            }.disabled(active)
            Group {
                edit("End speed", $model.inputs.drive.target, 0...200, step: 1, units: "mph")
                edit("End RPM", $model.inputs.drive.rpm, 0...9000, step: 50, units: "RPM")
                edit("Duration", $model.inputs.drive.tenths, 1...600, step: 1, units: "s", scale: 10)
                Toggle("Apply the pedal during the ramp", isOn: $model.inputs.drive.brake)
            }.disabled(active)
            HStack {
                Button(model.paused ? "Arm ramp" : "Run ramp") { model.startRamp() }
                    .buttonStyle(.borderedProminent)
                    .disabled(active || !model.canDrive || model.inputs.power != .running)
                Button("Hold speed") { model.holdSpeed() }
                    .disabled(!active || !model.canDrive)
                let part = active ? 1 - Double(r["rampLeft"]) / Double(max(1, r["rampMs"])) : 0
                GeometryReader { box in
                    ZStack(alignment: .leading) {
                        Rectangle().fill(Color.white.opacity(0.14))
                        Rectangle().fill(Color.signal).frame(width: box.size.width * part)
                    }
                }.frame(height: 4)
                    .accessibilityElement().accessibilityLabel("Ramp progress")
                    .accessibilityValue(String(format: "%.0f percent", part * 100))
            }
            Text("The ramp sets speed, RPM and longitudinal acceleration in virtual time. At the end, your pedal and acceleration settings return.")
                .foregroundColor(.dim).font(.caption).fixedSize(horizontal: false, vertical: true)
        }
    }
    private var sensors: some View {
        let manual = Binding<Int>(
            get: { linked ? DriveSettings.mph(r["ground"]) : model.inputs.values["ground", default: 0] },
            set: { model.set("ground", $0) })
        return VStack(alignment: .leading, spacing: 10) {
            HStack {
                Text("ABS inputs").font(.headline)
                Spacer()
                Toggle("Online", isOn: on("abs")).toggleStyle(.switch).controlSize(.small)
            }
            Group {
                Toggle("Ground speed follows road speed", isOn: Binding(get: { linked },
                    set: { linked in model.set("ground", linked ? -1 : DriveSettings.mph(r["road"])) }))
                edit("Ground speed", manual, 0...200, step: 1, units: "mph",
                     readout: linked ? String(format: "%.1f", Double(r["ground"]) / 160.9344) : nil)
                    .disabled(linked)
                HStack(spacing: 22) {
                    Toggle("Speed status", isOn: on("speedStatus"))
                    Toggle("Pedal status", isOn: on("pedalStatus"))
                }.help("The firmware checks both signal status and value. Clearing a status can prevent a timer from arming.")
            }.disabled(model.inputs.values["abs"] != 1)
        }
    }
    private var output: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("IPC display").font(.headline)
                Spacer()
                Text(r.image == nil ? "No active scan" : "Scan \(r["scans"])")
                    .font(.caption.monospacedDigit()).foregroundColor(.dim)
            }
            FirmwarePreview(reading: r)
            HStack(spacing: 10) {
                label("Road", String(format: "%.1f mph", Double(r["road"]) / 160.9344))
                label("Engine", "\(r["rpm"]) RPM")
                label("Longitudinal", String(format: "%.2f g", Double(r["lon"]) / 100))
            }
            Divider()
            HStack {
                WheelPad(model: model)
                Spacer()
                Text("⌥ arrows   Navigate\n⌥ Return    OK")
                    .font(.system(size: 12, design: .monospaced)).foregroundColor(.dim)
            }
        }
    }
    var body: some View {
        HStack(alignment: .top, spacing: 26) {
            VStack(alignment: .leading, spacing: 14) {
                motion
                Divider()
                sensors
            }.frame(maxWidth: .infinity, alignment: .topLeading)
            Divider()
            output.frame(maxWidth: .infinity, alignment: .topLeading)
        }.padding(.vertical, 4)
    }
}
