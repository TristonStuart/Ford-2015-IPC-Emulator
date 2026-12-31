import SwiftUI
import Foundation

/// Short-lived, read-only process. It owns no live session, vehicle
/// state, recording file or serial port. Closing the sheet cancels it.
@MainActor
final class InputCheck: ObservableObject {
    struct Row: Identifiable {
        let id: String
        let source: String
        let length: Int
        let checksum: String
    }
    struct Report {
        var boot = ""
        var rows = [Row]()
        var buses = [String]()
        var note = ""
    }
    @Published private(set) var report: Report?
    @Published private(set) var failure: String?
    private var process: Process?
    static func parse(_ text: String) throws -> Report {
        var report = Report()
        let slots = ["PBL", "EXE", "DATA", "EEPROM", "DFlash", "ROM"]
        for line in text.split(separator: "\n") {
            let fields = line.split(separator: " ").map(String.init)
            guard let name = fields.first else { continue }
            if name == "Boot" && fields.count == 3 {
                report.boot = fields[1] + "   ·   Entry " + fields[2]
            } else if slots.contains(name), fields.count == 4, let bytes = Int(fields[2]) {
                report.rows.append(Row(id: name, source: fields[1], length: bytes, checksum: fields[3]))
            } else if name == "Note" {
                report.note = fields.dropFirst().joined(separator: " ")
            } else if name == "CAN0" || name == "CAN1" {
                report.buses.append(fields.joined(separator: " "))
            }
        }
        guard report.rows.map(\.id) == slots && !report.boot.isEmpty
            && text.contains("PASS input check only.") else {
            throw LinkError.issue("The worker did not return a complete input report.")
        }
        return report
    }
    func run(_ profile: Profile, executable: URL) {
        cancel()
        report = nil
        failure = nil
        guard profile.complete else {
            failure = profile.timingIssue ?? "Choose the required boot file."
            return
        }
        let worker = Process()
        let output = Pipe()
        worker.executableURL = executable
        worker.arguments = ["--check-inputs"] + profile.setupArguments
        worker.standardInput = FileHandle.nullDevice
        worker.standardOutput = output
        worker.standardError = output
        do { try worker.run() }
        catch { failure = error.localizedDescription; return }
        process = worker
        DispatchQueue.global(qos: .userInitiated).async {
            let bytes = output.fileHandleForReading.readDataToEndOfFile()
            worker.waitUntilExit()
            let text = String(decoding: bytes, as: UTF8.self)
            DispatchQueue.main.async { [weak self] in
                guard let self, self.process === worker else { return }
                self.process = nil
                guard worker.terminationStatus == 0 else {
                    self.failure = text.split(separator: "\n").last.map(String.init)
                        ?? "The input check stopped without a report."
                    return
                }
                do { self.report = try Self.parse(text) }
                catch { self.failure = error.localizedDescription }
            }
        }
    }
    func cancel() {
        if let process, process.isRunning { process.terminate() }
        process = nil
    }
}

struct InputCheckView: View {
    @ObservedObject var check: InputCheck
    let selection: Profile
    var confirm: (() -> Void)?
    @State private var copied = false
    @Environment(\.dismiss) private var dismiss
    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                Text(confirm == nil ? "Check inputs" : "Review inputs").font(.title2.weight(.semibold))
                Spacer()
                Button(confirm == nil ? "Done" : "Back") { dismiss() }.keyboardShortcut(.cancelAction)
            }
            Divider()
            if let report = check.report {
                Text(report.boot).font(.system(size: 13, weight: .medium, design: .monospaced))
                    .foregroundColor(.signal)
                Grid(alignment: .leading, horizontalSpacing: 30, verticalSpacing: 7) {
                    GridRow {
                        Text("Slot")
                        Text("Source")
                        Text("Bytes").gridColumnAlignment(.trailing)
                        Text("CRC32").gridColumnAlignment(.trailing)
                    }.foregroundColor(.dim)
                    Divider()
                    ForEach(report.rows) { row in
                        GridRow {
                            Text(row.id)
                            Text(row.source)
                            Text(row.length == 0 ? "—" : row.length.formatted())
                            Text(row.checksum == "-" ? "—" : row.checksum)
                        }.foregroundColor(row.length == 0 ? Color.dim : Color.primary)
                    }
                }.font(.system(size: 13, design: .monospaced)).textSelection(.enabled)
                Divider()
                ForEach(report.buses, id: \.self) { line in
                    Text(line).font(.system(size: 12, design: .monospaced))
                }
                if !report.note.isEmpty { Text(report.note).foregroundColor(.amber) }
                Text("Sizes and checksums describe the loaded images. EEPROM is shown in physical order. No guest instructions ran.")
                    .foregroundColor(.dim).font(.callout)
                if let apply = confirm {
                    Divider()
                    Text(selection.boot.rawValue + "   ·   " + selection.coverage.rawValue + "   ·   " + selection.timingMode.label)
                        .font(.headline)
                    if selection.graphics.isEmpty {
                        Text("Graphics are absent. The LCD may stay blank.").foregroundColor(.amber)
                    }
                    HStack {
                        Text("Apply, then press the ignition button.").foregroundColor(.dim)
                        Spacer()
                        Button("Apply", action: apply).keyboardShortcut(.defaultAction)
                    }
                }
            } else if let message = check.failure {
                Text("Input check failed").foregroundColor(.amber).font(.headline)
                Text(message).textSelection(.enabled)
                Button(copied ? "Report copied" : "Copy diagnostic report") {
                    copied = Diagnostics.copy(Diagnostics.report(selection, Reading(), phase: .inputError))
                }.help("Copies settings only. File paths and error text stay local.")
                Text("Return to the profile to change the files or bus settings.")
                    .font(.callout).foregroundColor(.dim)
            } else {
                HStack(spacing: 14) {
                    ProgressView().controlSize(.small)
                    Text("Reading the selected files…")
                }
            }
        }.padding(22).frame(width: 492, alignment: .leading)
            .background(Color.panel).preferredColorScheme(.dark)
            .onDisappear { check.cancel() }
    }
}
