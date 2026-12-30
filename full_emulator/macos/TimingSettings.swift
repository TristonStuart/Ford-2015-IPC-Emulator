import SwiftUI

extension Profile {
    enum Timing: String, CaseIterable, Codable {
        case fixed, core, board
        var label: String {
            switch self {
            case .fixed: return "Fixed · 4 clocks"
            case .core: return "CPU estimate"
            case .board: return "Board estimate"
            }
        }
        var explanation: String {
            switch self {
            case .fixed:
                return "Baseline. Each CPU slot costs four system clocks."
            case .core:
                return "Estimate instruction costs and load dependencies with ideal memory."
            case .board:
                return "Estimate CPU costs plus flash read buffers and peripheral wait states."
            }
        }
    }
    var timingMode: Timing {
        get { timing ?? .fixed }
        set { timing = newValue }
    }
    var writeMicros: Int {
        get { eepromCycle ?? 2000 }
        set { eepromCycle = newValue }
    }
    var timingIssue: String? {
        if boot == .pattern { return nil }
        if hasLog, let routeCAN, !(0...1).contains(routeCAN) { return "Select CAN0 or CAN1." }
        if [crystal, pll, writeMicros].contains(where: { UInt32(exactly: $0) == nil }) {
            return "Clock and chip settings require unsigned 32-bit values."
        }
        if [rate0, rate1].contains(where: { !(1...64_000_000).contains($0) }) {
            return "A wire needs a positive rate no higher than the reference clock."
        }
        return nil
    }

    func containsInput(_ url: URL) -> Bool {
        let path = url.standardizedFileURL.resolvingSymlinksInPath()
        let id = try? path.resourceValues(forKeys: [.fileResourceIdentifierKey]).fileResourceIdentifier
        return [pbl, exe, graphics, eeprom, flash, romPath, canLog ?? ""].contains { input in
            guard !input.isEmpty else { return false }
            let current = URL(fileURLWithPath: input).standardizedFileURL.resolvingSymlinksInPath()
            if current == path { return true }
            guard let id, let other = try? current.resourceValues(forKeys: [.fileResourceIdentifierKey])
                .fileResourceIdentifier else { return false }
            return id.isEqual(other)
        }
    }
}

struct TimingSettings: View {
    @Binding var profile: Profile
    private func field(_ name: String, _ value: Binding<Int>) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(name).font(.caption).foregroundColor(.dim)
            TextField(name, value: value, format: .number.grouping(.never))
                .font(.system(size: 13, design: .monospaced))
        }
    }
    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Picker("Timing", selection: $profile.timingMode) {
                ForEach(Profile.Timing.allCases, id: \.self) { timing in
                    Text(timing.label).tag(timing)
                }
            }.pickerStyle(.segmented)
            Text(profile.timingMode.explanation).font(.caption).foregroundColor(.dim)
            HStack(spacing: 14) {
                field("Crystal · Hz", $profile.crystal)
                field("PLL lock · µs", $profile.pll)
                field("EEPROM cycle · µs", $profile.writeMicros)
            }
            HStack(spacing: 14) {
                field("CAN0 · bit/s", $profile.rate0)
                field("CAN1 · bit/s", $profile.rate1)
                VStack(alignment: .leading, spacing: 4) {
                    Text("I²C1").font(.caption).foregroundColor(.dim)
                    Picker("I²C1", selection: $profile.i2cMode) {
                        ForEach(Profile.I2CMode.allCases, id: \.self) { mode in Text(mode.rawValue).tag(mode) }
                    }.labelsHidden().frame(height: 23, alignment: .leading)
                }.frame(maxWidth: .infinity, alignment: .leading)
            }
            Text("A zero crystal removes the source. A zero EEPROM cycle commits immediately. "
                + (profile.litPanel ? "LED drivers model the suspected PCA9952/55 pair and enable firmware gauge colors."
                    : "Open leaves I²C1 unanswered. Test pair supplies byte registers at 0x60 and 0x61."))
                .fixedSize(horizontal: false, vertical: true).font(.caption).foregroundColor(.dim)
            PlaybackSettings(selection: $profile)
            if let issue = profile.timingIssue {
                Text(issue).foregroundColor(.amber).font(.caption)
            }
        }
    }
}
