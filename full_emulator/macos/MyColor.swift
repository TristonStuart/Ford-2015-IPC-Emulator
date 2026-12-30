import SwiftUI

// [OBSERVER COLOR-02] The transmitted selection has no calibrated
// chromaticity. These sRGB swatches approximate a pair of cabin lights.
// Gauge ink is always computed from driver outputs in PanelLighting.
struct PaintRequest: Equatable {
    let index: Int
    let rgb: [Int]
    init?(_ reading: Reading, _ prefix: String) {
        guard let code = reading.fields[prefix + "Color"], let n = Int(code) else { return nil }
        index = n
        rgb = ["R", "G", "B"].map { reading[prefix + $0] }
    }
    private static let names = ["Off", "Ice Blue", "White", "Green", "Purple", "Blue", "Orange", "Red"]
    private static let inks = [0, 0x64e9ff, 0xf9f9fc, 0x34f370, 0xb75bff, 0x2880ff, 0xff812e, 0xff2936]
    var label: String {
        if Self.names.indices.contains(index) { return Self.names[index] }
        if index == 8 { return "RGB " + rgb.map(String.init).joined(separator: " ") }
        return "Unknown"
    }
    var light: CGColor? {
        if (1...7).contains(index) { return color(Self.inks[index]) }
        guard index == 8, rgb.allSatisfy({ (1...5).contains($0) }) else { return nil }
        // The menu scales from 1…5, with 1 the weakest component.
        let levels: [CGFloat] = [0.08, 0.30, 0.52, 0.76, 1.0]
        return CGColor(
            srgbRed: levels[rgb[0] - 1], green: levels[rgb[1] - 1],
            blue: levels[rgb[2] - 1], alpha: 1)
    }
}

/// Mirrors only the controls on the virtual BCM. Rust selects the CAN
/// payload and the firmware controls both RGB drivers and white PWM.
enum PanelMode: String, CaseIterable {
    case auto = "Auto"
    case day = "Day"
    case night = "Night"
    var command: String { "set panelMode " + rawValue.lowercased() }
}

struct PanelControls: View {
    @ObservedObject var model: Workbench

    var body: some View {
        let day = model.inputs.dayControls
        let level = day ? "dayLevel" : "nightLevel"
        let limit = day ? 6 : 12
        let title = day ? "Day level" : "Night level"
        VStack(spacing: 9) {
            Picker(
                "Panel mode",
                selection: Binding(
                    get: { model.inputs.panelMode }, set: { model.selectPanelMode($0) })
            ) {
                ForEach(PanelMode.allCases, id: \.self) { Text($0.rawValue).tag($0) }
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .help("Auto follows the parking lights. Day and Night override that switch for the panel.")
            HStack(spacing: 8) {
                Text(title)
                Slider(
                    value: Binding(
                        get: { Double(model.inputs.values[level, default: limit]) },
                        set: { model.set(level, Int($0.rounded())) }), in: 1...Double(limit), step: 1
                )
                .id(level).accessibilityLabel(title)
                Text("\(model.inputs.values[level,default:limit]) / \(limit)").monospacedDigit()
                    .frame(width: 47, alignment: .trailing)
            }
        }
        .disabled(model.inputs.values["bcm"] == 0)
    }
}

extension Reading {
    var panelStatus: String {
        guard let code = fields["panelCode"].flatMap(Int.init) else { return "Awaiting BCM" }
        switch code {
        case 0: return "No request"
        case 1...12: return "Night  \(code)/12"
        case 13...18: return "Day  \(code-12)/6"
        default: return "Code  \(code)"
        }
    }
}

struct CabinLight: Equatable {
    let request: PaintRequest
    let low: Bool

    init?(frame: Reading, active: Bool, panel: PanelLighting?) {
        let parking = frame["lamps"] & (1 << Telltale.parking.rawValue) != 0
        let lit = panel?.left.energized == true || panel?.right.energized == true
        // [OBSERVER COLOR-02] The IPC continues to advertise the saved
        // color in daylight. Only a night request lights the cabin preview.
        guard (1...12).contains(frame["panelCode"]), active || parking,
            frame["standby"] == 0, parking || lit,
            let choice = PaintRequest(frame, "ambient"), choice.light != nil
        else { return nil }
        request = choice
        low = frame["ambientLow"] == 1
    }

    func reflect(in c: CGContext) {
        // Cabin preview outside the instrument mask. These pools are a
        // visualization of the cabin command, not illumination of the LCD.
        guard let ink = request.light else { return }
        let intensity: CGFloat = low ? 0.42 : 1
        let rgb = CGColorSpace(name: CGColorSpace.sRGB)!
        let colors = [0.64, 0.31, 0.080, 0].map { ink.copy(alpha: CGFloat($0) * intensity)! }
        let gradient = CGGradient(colorsSpace: rgb, colors: colors as CFArray, locations: [0, 0.4, 0.71, 1])!
        for x: CGFloat in [384, 1216] {
            c.saveGState()
            c.translateBy(x: x, y: 563)
            c.scaleBy(x: 1, y: 0.25)
            c.drawRadialGradient(
                gradient, startCenter: .zero, startRadius: 0,
                endCenter: .zero, endRadius: 380, options: [])
            c.restoreGState()
        }
    }
}

struct MyColorControl: View {
    @ObservedObject var model: Workbench
    @State private var expanded = false

    var body: some View {
        let r = model.reading
        let panel = PanelLighting(r)
        let cabin = CabinLight(frame: r, active: model.inputs.power != .off, panel: panel)
        VStack(alignment: .leading, spacing: 8) {
            Text("LIGHTING").font(.system(size: 10, weight: .semibold)).tracking(1.2).foregroundColor(.dim)
            Button {
                expanded.toggle()
            } label: {
                HStack(spacing: 6) {
                    HStack(spacing: 2) {
                        swatch(panel?.left.energized == true ? panel?.left.ink() : nil)
                        swatch(panel?.right.energized == true ? panel?.right.ink() : nil)
                        swatch(cabin?.request.light)
                    }
                    Text("MyColor")
                    Image(systemName: "chevron.up").font(.system(size: 9)).foregroundColor(.dim)
                }
                .frame(width: 107)
            }
            .accessibilityLabel("MyColor lighting")
            .help("Tach, speedometer and cabin light. Choose colors with the cluster wheel.")
            .popover(isPresented: $expanded, arrowEdge: .top) {
                MyColorPanel(model: model)
            }
            Text(
                model.connected
                    ? r.panelStatus
                    : (model.profile.replayOnly ? "CAN replay" : model.inputs.panelMode.rawValue)
            )
            .help("Last received BCM illumination level")
            .font(.system(size: 11, design: .monospaced)).foregroundColor(.dim)
        }
    }
    private func swatch(_ ink: CGColor?) -> some View {
        RoundedRectangle(cornerRadius: 2).fill(ink.map { Color(cgColor: $0) } ?? Color.graphite)
            .frame(width: 7, height: 11)
            .overlay(RoundedRectangle(cornerRadius: 2).stroke(Color.white.opacity(0.22)))
    }
}

struct MyColorPanel: View {
    @ObservedObject var model: Workbench
    private func line(_ title: String, ink: CGColor?, name: String, value: String) -> some View {
        HStack(spacing: 10) {
            RoundedRectangle(cornerRadius: 3).fill(ink.map { Color(cgColor: $0) } ?? Color.graphite)
                .frame(width: 23, height: 16)
                .overlay(RoundedRectangle(cornerRadius: 3).stroke(Color.edge))
            Text(title).frame(width: 68, alignment: .leading)
            Text(name).fontWeight(.medium)
            Spacer()
            Text(value).foregroundColor(.dim)
        }
    }
    private func output(_ title: String, face: PanelLighting.Face?) -> some View {
        let lit = face?.energized == true
        let label = lit ? (face?.white == 0 ? "RGB" : "White PWM") : "Unlit"
        let duty = face.map { item in
            item.white > 0
                ? String(format: "%.1f%%", Double(item.white) * 100 / 65535)
                : "Group \(item.group)"
        }
        return line(
            title, ink: lit ? face?.ink() : nil, name: label,
            value: duty ?? model.profile.i2cMode.rawValue)
    }
    var body: some View {
        let sample = model.reading
        let lights = PanelLighting(sample)
        let ambient = CabinLight(frame: sample, active: model.inputs.power != .off, panel: lights)
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("MyColor").font(.headline)
                Spacer()
                Text(model.connected ? sample.panelStatus : "Ignition off")
                    .font(.system(size: 12, design: .monospaced)).foregroundColor(.dim)
            }
            HStack {
                Text("Saved gauge color")
                Spacer()
                Text(PaintRequest(sample, "gauge")?.label ?? "—")
            }
            output("Tach", face: lights?.left)
            output("Speed", face: lights?.right)
            line(
                "Ambient", ink: ambient?.request.light,
                name: PaintRequest(sample, "ambient")?.label ?? "—",
                value: ambient.map { $0.low ? "Low" : "High" } ?? "Unlit")
            Divider()
            if model.profile.replayOnly {
                Text("Playback supplies the vehicle signals.")
            } else {
                PanelControls(model: model)
                Text("Auto follows the parking lights. Day keeps your saved colors for the next night drive.")
                    .font(.caption).foregroundColor(.dim)
                Toggle(
                    "Parking lights",
                    isOn: Binding(
                        get: { model.inputs.values["parking"] == 1 },
                        set: { model.set("parking", $0 ? 1 : 0) }))
            }
            if !model.profile.litPanel {
                Text("For gauge lighting choose Firmware Profile → Timing and buses → I²C1 → LED drivers.")
                    .foregroundColor(.amber)
            } else if model.inputs.values["bcm"] == 0 && !model.profile.replayOnly {
                Text("The BCM is offline. Enable it in Signals to send lighting changes.").foregroundColor(
                    .amber)
            }
            if !model.profile.replayOnly {
                Text(
                    model.inputs.dayControls
                        ? "Select Night to adjust colors in Settings → MyColor using the wheel."
                        : "Use the wheel to open Settings → MyColor. Choose Gauge Color, Ambient Light or Set MyColor. Press OK to confirm."
                )
                .foregroundColor(.dim)
            }
        }.font(.system(size: 13)).frame(width: 330, alignment: .leading).padding(17)
            .fixedSize(horizontal: false, vertical: true).background(Color.panel).preferredColorScheme(.dark)
    }
}
