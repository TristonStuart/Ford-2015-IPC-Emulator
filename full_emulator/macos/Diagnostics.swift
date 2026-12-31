import AppKit
import SwiftUI

/// [OBSERVER BOOT-01] Five seconds of virtual time is a cue for help.
/// No timeout, retry, replacement boot path or coverage change occurs.
enum Diagnostics {
    enum Phase: String {
        case idle = "Ignition off"
        case starting = "Starting"
        case inputError = "Input check failed"
        case workerError = "Worker unavailable"
        case coverage = "Unmodeled access"
        case modelStop = "Model stopped"
        case standby = "IPC standby"
        case checkstop = "Checkstop reset"
        case resets = "Guest resets"
        case loader = "No application entry observed"
        case noDisplay = "Application entered with no populated LCD"
        case scan = "LCD scanout active"
        case off = "Key off"
    }

    static func phase(_ profile: Profile, _ r: Reading, keyOff: Bool = false) -> Phase {
        if r.error != nil {
            let kind = r.fields["faultKind"] ?? ""
            return ["UnsupportedRegister", "Register", "Unmapped", "UnsupportedDma"].contains(kind)
                ? .coverage : .modelStop
        }
        if r.fields.isEmpty { return .idle }
        if r["standby"] != 0 { return .standby }
        if keyOff { return .off }
        if r["lcdPopulated"] == 1 { return .scan }
        if r.fields["reset"] == "Checkstop" { return .checkstop }
        if r["resets"] > 1 && ["WatchdogExpired","WatchdogAccess","Software"].contains(r.fields["reset"] ?? "") {
            return .resets
        }
        guard r["bootTicks"] >= 5 * 64_000_000, profile.boot != .pattern else { return .starting }
        if profile.boot == .reset && r["appExecuted"] == 0 { return .loader }
        return r["appExecuted"] == 1 ? .noDisplay : .starting
    }

    static func note(_ phase: Phase, profile: Profile, reading r: Reading) -> String {
        switch phase {
        case .loader:
            return profile.exe.isEmpty
                ? "No application was supplied. A PBL can run without a display."
                : "No instruction has retired in application flash since reset. Check image compatibility and the processor events. Application only skips the PBL and cannot validate reset behavior."
        case .noDisplay:
            return profile.graphics.isEmpty
                ? "The application executed. No graphics image was selected. Review the DATA slot."
                : "Application flash executed, but the current LCD has no populated scan. Inspect display timing and layers in Hardware Monitor."
        case .checkstop:
            if r["stopAddress"] == 0xc3fa0020 && profile.coverage == .strict {
                return "Strict reports an error at the disputed eMIOS register. The Unused slots experiment acknowledges these writes. Real hardware behavior is unverified. See MAP-01."
            }
            return "The modeled processor reset after a checkstop. Inspect the last fault address and processor events before changing settings."
        case .resets: return "The guest has reset more than once. Check the reset cause and event history."
        case .standby: return "The processor clock is stopped. A modeled wake event can restart the IPC."
        case .off: return "The controller remains powered during shutdown. The LCD can go blank."
        case .coverage: return "The model does not cover this access. Inspect the stopped session before changing profiles."
        case .modelStop: return "The worker stopped execution. Inspect the processor and the local error for the cause."
        case .idle: return "Choose a profile and press the ignition button to begin."
        case .starting: return "Waiting for a populated scan. A debugger pause also stops virtual time."
        case .scan: return "The display controller has produced a populated scan. This alone cannot establish hardware accuracy."
        case .inputError: return "Check the selected images and the required slots."
        case .workerError: return "Check the bundled worker and the selected inputs."
        }
    }

    // Construct the report from typed fields only. Never export a whole
    // profile, worker header, file error, PC history, image or serial buffer.
    static func report(_ p: Profile, _ r: Reading, phase: Phase) -> String {
        let os = ProcessInfo.processInfo.operatingSystemVersion
        var lines = ["Ford 2015 IPC Emulator " + Release.version,
                     "macOS \(os.majorVersion).\(os.minorVersion).\(os.patchVersion)",
                     "State   " + phase.rawValue, "Boot    " + p.boot.rawValue]
        if p.boot != .pattern {
            func format(_ path: String) -> String {
                if path.isEmpty { return "absent" }
                switch URL(fileURLWithPath: path).pathExtension.lowercased() {
                case "vbf": return "VBF"
                case "zip": return "ZIP"
                default: return "raw"
                }
            }
            let pbl = p.boot == .reset ? format(p.pbl) : "omitted"
            let eeprom = p.eeprom.isEmpty && p.memory != .gtExample ? "absent" : p.memory.rawValue
            lines += ["Model   \(p.coverage.rawValue) / \(p.timingMode.rawValue) / I2C \(p.i2cMode.rawValue)",
                      "Inputs  PBL \(pbl), EXE \(format(p.exe)), DATA \(format(p.graphics))",
                      "Storage EEPROM \(eeprom), DFlash \(format(p.flash)), ROM \(format(p.romPath))",
                      "CAN     \(p.rate0) / \(p.rate1) bit/s, " + (p.hasLog ? (p.replayOnly ? "replay" : "mixed") : "generated")]
        }
        if !r.fields.isEmpty {
            lines.append("Run     \(r["tick"]) ticks, \(r["ops"]) retired, \(r["resets"]) resets, \(r["stops"]) checkstops")
            let entry = r["appExecuted"] == 1 ? "yes" : "no"
            lines.append("Boot    \(r["bootTicks"]) ticks since reset")
            if p.boot != .pattern { lines.append("Application ran since reset   " + entry) }
            let populated = r["lcdPopulated"] == 1 ? "yes" : "no"
            lines.append("LCD     \(r["width"]) x \(r["height"]), scans \(r["scans"]), populated \(populated)")
            lines.append("Bus     \(r["assumed"]) assumed, \(r["unknown"]) unknown, \(r["disputed"]) disputed")
            if let cause = r.fields["reset"], ["Software","Checkstop","WatchdogExpired","WatchdogAccess","StandbyWake","Host"].contains(cause) {
                lines.append("Last reset   " + cause)
            }
            if r.fields["stopAddress"] != nil { lines.append("Checkstop address   0x" + r.hex("stopAddress")) }
            if let kind = r.fields["faultKind"], ["UnsupportedRegister","Unmapped","UnsupportedDma","MissingImage","Alignment","OperandAlignment","ReadOnly","TransferError","Instruction","Identity","Register","Division"].contains(kind) {
                lines.append("Model stop   " + kind)
            }
            if r.fields["faultAddress"] != nil { lines.append("Model fault address 0x" + r.hex("faultAddress")) }
        }
        return lines.joined(separator: "\n")
    }

    @MainActor static func copy(_ text: String) -> Bool {
        let pasteboard = NSPasteboard.general
        pasteboard.clearContents()
        return pasteboard.setString(text, forType: .string)
    }
}

extension Workbench {
    var phase: Diagnostics.Phase {
        if fault != nil && !connected { return .workerError }
        if connected && reading.fields.isEmpty { return .starting }
        return Diagnostics.phase(profile, reading, keyOff: connected && inputs.power == .off)
    }
    func diagnosticSnapshot() -> DiagnosticSnapshot {
        DiagnosticSnapshot(title: phase.rawValue,
                           note: Diagnostics.note(phase, profile: profile, reading: reading),
                           report: Diagnostics.report(profile, reading, phase: phase))
    }
}

struct DiagnosticSnapshot: Identifiable {
    let id = UUID()
    let title, note, report: String
}

struct DiagnosticView: View {
    let snapshot: DiagnosticSnapshot
    @Environment(\.dismiss) var dismiss
    @State private var result = ""
    var body: some View {
        VStack(alignment: .leading, spacing: 13) {
            HStack {
                Text("Boot diagnostics").font(.title2.weight(.semibold))
                Spacer()
                Button("Done") { dismiss() }.keyboardShortcut(.cancelAction)
            }
            Divider()
            Text(snapshot.title).font(.headline).foregroundColor(.signal)
            Text(snapshot.note).fixedSize(horizontal: false, vertical: true)
            Text(snapshot.report).font(.system(size: 12, design: .monospaced))
                .textSelection(.enabled).lineSpacing(3).padding(12)
                .frame(maxWidth: .infinity, alignment: .leading).background(Color.graphite)
            Text("Only the snapshot above is copied. No file names, vehicle data, register values or traffic.")
                .foregroundColor(.dim).font(.callout).fixedSize(horizontal: false, vertical: true)
            HStack {
                Text(result).foregroundColor(.dim)
                Spacer()
                Button("Copy diagnostic report") {
                    result = Diagnostics.copy(snapshot.report) ? "Copied to clipboard" : "Could not copy"
                }.keyboardShortcut(.defaultAction)
            }
        }.padding(22).frame(width: 560).background(Color.panel).preferredColorScheme(.dark)
    }
}
