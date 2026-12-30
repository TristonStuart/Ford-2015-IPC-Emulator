import SwiftUI

// Commands go to either the virtual PCM or a physical input of the board.
// These controls have no path to rendered pixels or needle positions.
struct SensorInputs {
    var temperatures: [String: Int] = [:]
    var pressure = 0
    var oilLow = false
    var idle = 0
    var supply = 600
    var senderA = 300
    var senderB = 300

    var commands: [String] {
        ["head", "oil", "trans"].map { key in
            "set \(key) " + (temperatures[key].map(String.init) ?? "auto")
        } + [
            "set boost \(pressure)", "set oilLow \(oilLow ? 1 : 0)", "set idleStatus \(idle)",
            "analog 36 \(supply)", "analog 33 \(senderA)", "analog 34 \(senderB)"
        ]
    }
}

struct SensorsView: View {
    @ObservedObject var model: Workbench
    private var inputs: SensorInputs { model.inputs.sensors }
    private var pcmOnline: Bool { model.inputs.values["pcm"] == 1 }
    private var moduleStatus: String {
        if !pcmOnline { return "Offline" }
        if !model.connected { return "Ready" }
        return model.reading["busQuiet"] == 1 ? "Quiet" : "Online"
    }
    private func bind<T>(_ key: WritableKeyPath<SensorInputs,T>) -> Binding<T> {
        Binding(get: { model.inputs.sensors[keyPath: key] },
                set: { next in model.updateSensors { $0[keyPath: key] = next } })
    }
    private func section(_ title: String, _ description: String) -> some View {
        HStack {
            Text(title).font(.system(size: 15, weight: .bold, design: .monospaced))
            Text(description).font(.system(size: 12)).foregroundColor(.dim)
        }
    }
    private func sample(_ name: String, _ level: Binding<Int>, _ range: ClosedRange<Int>,
        step: Int = 1, units: String = "", precision: Bool = false) -> some View {
        let number = level.wrappedValue
        let value = precision ? String(format: "%.1f", Double(number)/10) : String(number)
        return HStack(spacing: 8) {
            Text(name).frame(width: 112, alignment: .leading)
            Slider(value: Binding(get: { Double(level.wrappedValue) },
                set: { value in
                    let rounded = Int((value / Double(step)).rounded()) * step
                    let clamped = max(range.lowerBound, min(range.upperBound, rounded))
                    if clamped != level.wrappedValue { level.wrappedValue = clamped }
                }),
                in: Double(range.lowerBound)...Double(range.upperBound))
                .accessibilityLabel(name)
            Text(value + units).font(.system(size: 12, design: .monospaced))
                .frame(width: precision ? 84 : 60, alignment: .trailing)
            Stepper(name, value: level, in: range, step: step).labelsHidden().controlSize(.small)
        }
    }
    private func temperature(_ name: String, _ key: String, _ reading: String) -> some View {
        let linked = inputs.temperatures[key] == nil
        let value = Binding<Int>(
            get: { inputs.temperatures[key] ?? model.reading[reading] },
            set: { next in model.updateSensors { $0.temperatures[key] = next } })
        return HStack(spacing: 10) {
            if linked && model.reading.fields[reading] == nil {
                Text(name).frame(width: 112, alignment: .leading)
                Spacer()
                Text("Follows coolant").foregroundColor(.dim)
            } else {
                sample(name, value, -60...195, units: " °C")
                    .disabled(linked)
            }
            Toggle("Auto", isOn: Binding(get: { linked }, set: { auto in
                let initial = model.reading.fields[reading] == nil
                    ? model.inputs.values["coolant", default: 90] : model.reading[reading]
                model.updateSensors { $0.temperatures[key] = auto ? nil : initial }
            })).controlSize(.small)
        }.frame(minHeight: 24)
    }
    private var gauges: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                section("PCM", "Gauge inputs")
                Spacer()
                Text(moduleStatus).foregroundColor(pcmOnline ? .dim : .amber)
            }
            Divider()
            VStack(alignment: .leading, spacing: 10) {
                temperature("Cylinder head", "head", "headC")
                temperature("Engine oil", "oil", "oilC")
                temperature("Transmission", "trans", "transC")
                Text("Auto follows the coolant setting on Modules.").foregroundColor(.dim).font(.caption)
                Divider()
                sample("Boost / vacuum", bind(\.pressure), -1000...1500, step: 5, units: " kPa", precision: true)
                HStack {
                    Button("−60 kPa") { model.updateSensors { $0.pressure = -600 } }
                    Button("0 kPa") { model.updateSensors { $0.pressure = 0 } }
                    Button("+50 kPa") { model.updateSensors { $0.pressure = 500 } }
                    Spacer()
                    Text("Relative to ambient").font(.caption).foregroundColor(.dim)
                }.controlSize(.small)
                Divider()
                Toggle("Low oil pressure request", isOn: bind(\.oilLow))
                Picker("Idle notice", selection: bind(\.idle)) {
                    Text("Clear").tag(0)
                    Text("Countdown").tag(1)
                    Text("Shut off").tag(2)
                }.pickerStyle(.segmented)
                Text("These are PCM messages. The IPC controls warning delays and acknowledgements.")
                    .font(.caption).foregroundColor(.dim).fixedSize(horizontal: false, vertical: true)
            }.disabled(!pcmOnline)
            Divider()
            HStack {
                WheelPad(model: model)
                Spacer()
                Text("⌥ arrows   Navigate\n⌥ Return    OK")
                    .font(.system(size: 12, design: .monospaced)).foregroundColor(.dim)
            }
        }.frame(maxWidth: .infinity, alignment: .topLeading)
    }
    private var hardware: some View {
        VStack(alignment: .leading, spacing: 9) {
            section("ADC", "Direct board inputs · 10-bit codes")
            Divider()
            sample("36   Supply", bind(\.supply), 0...1023)
            sample("33   Fuel A", bind(\.senderA), 0...1023)
            sample("34   Fuel B", bind(\.senderB), 0...1023)
            HStack {
                Button("Supply 600") { model.updateSensors { $0.supply = 600 } }
                Button("Supply 690") { model.updateSensors { $0.supply = 690 } }
                Button("Reset fuel") { model.updateSensors { $0.senderA = 300; $0.senderB = 300 } }
            }.controlSize(.small)
            Text("AJ displayed 12.4 V at 600 and 14.2 V at 690. Extreme codes can stop scanout. Set fuel before power-on for a cold reading.")
                .font(.caption).foregroundColor(.dim).fixedSize(horizontal: false, vertical: true)
            Divider()
            HStack {
                section("LCD", "Firmware output")
                Spacer()
                Text(model.reading["standby"] == 1 ? "Standby" : model.reading.image == nil ? "No active scan" :
                    "Scan \(model.reading["scans"])").font(.caption.monospacedDigit()).foregroundColor(.dim)
            }
            FirmwarePreview(reading: model.reading)
        }.frame(maxWidth: .infinity, alignment: .topLeading)
    }
    var body: some View {
        HStack(alignment: .top, spacing: 26) {
            gauges
            Divider()
            hardware
        }.padding(.vertical, 3)
    }
}

/// Present the worker's last scan. A stopped or blank display has no substitute pixels.
struct FirmwarePreview: View {
    let reading: Reading
    var body: some View {
        Color.black.aspectRatio(480.0/272, contentMode: .fit).overlay {
            if let image = reading.image {
                Image(decorative: image, scale: 1).resizable().interpolation(.high).scaledToFit()
            }
        }.overlay(Rectangle().stroke(Color.white.opacity(0.12)))
            .frame(maxWidth: 480).frame(maxWidth: .infinity)
    }
}
