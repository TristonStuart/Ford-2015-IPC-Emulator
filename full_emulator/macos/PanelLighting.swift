import SwiftUI

/// These inputs are measured outputs of the simulated chips. The host
/// never looks at the selected menu item or the requested dimmer level.
struct PanelLighting: Equatable {
    let left: Face
    let right: Face
    init?(_ frame: Reading) {
        guard frame.fields["ledGroup0"] != nil, frame.fields["ledGroup1"] != nil else { return nil }
        left = Face(frame, index: 0)
        right = Face(frame, index: 1)
    }

    struct Face: Equatable {
        let group: Int
        let red: Int
        let green: Int
        let blue: Int
        let white: Int
        var energized: Bool { red + green + blue + white > 0 }
        init(_ frame: Reading, index: Int) {
            group = frame["ledGroup\(index)"]
            red = frame["red\(index)"]
            green = frame["green\(index)"]
            blue = frame["blue\(index)"]
            white = frame["white\(index)"]
        }

        // [OBSERVER LED-05] Provisional optical gains. Current and
        // duty are linear, screen values use a display transfer curve.
        // Printed markings reflect some room light with no drive.
        func ink(scale: CGFloat = 1, alpha: CGFloat = 1) -> CGColor {
            guard energized else {
                return CGColor(srgbRed: 0.55 * scale, green: 0.57 * scale, blue: 0.59 * scale, alpha: alpha)
            }
            // [OBSERVER LED-05] Compress the white channel's dynamic
            // range continuously. The former 10x gain clipped every day
            // level to white and made the day dimmer look unresponsive.
            let whiteLight = pow(Double(white) / 65_535, 0.32)
            func channel(_ v: Int, _ gain: Double) -> CGFloat {
                let radiance = gain * Double(v) / 65_535 + whiteLight
                return scale * CGFloat(pow(min(1.0, 0.019 + radiance), 1.0 / 2.2))
            }
            return CGColor(srgbRed: channel(red, 5.65), green: channel(green, 5.1),
                 blue: channel(blue, 14.7), alpha: alpha)
        }
    }
}

struct LightingReadout: View {
    let lights: PanelLighting
    private func line(_ address: String, _ face: PanelLighting.Face) -> some View {
        HStack(spacing: 7) {
            RoundedRectangle(cornerRadius: 2).fill(Color(cgColor: face.ink())).frame(width: 20, height: 11)
            Text(address)
            Text("Group \(face.group)")
            Text("RGB \(face.red) \(face.green) \(face.blue)")
            Text("W \(face.white)")
        }
    }
    var body: some View {
        HStack(spacing: 16) {
            line("0x60", lights.left)
            Divider().frame(height: 12)
            line("0x61", lights.right)
        }.font(.system(size: 11, design: .monospaced)).foregroundColor(.dim)
            .help("Current-weighted drive and white PWM, scaled to 0…65535. Optical gains are estimates.")
    }
}
