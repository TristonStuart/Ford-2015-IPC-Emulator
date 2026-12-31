import SwiftUI
import Foundation

/// Run with invented filenames, free-form failures and payloads. Any
/// accidental inclusion in the shared report is a regression.
@MainActor func checkDiagnostics() throws {
    var selection = Profile()
    let privateText = "DO-NOT-COPY"
    selection.pbl = "/\(privateText)/boot.bin"
    selection.naming = privateText
    selection.exe = "/\(privateText)/application.zip"
    selection.eeprom = "\(privateText).abt"
    selection.memory = .asBuilt
    selection.canLog = privateText
    selection.pvr = privateText
    var r = Reading()
    r.fields = ["region":privateText, "faultKind":privateText, "reset":privateText,
                "workerVersion":privateText, "pc":privateText, "tick":privateText, "bootTicks":"320000000"]
    r.traffic = [privateText]
    r.serial = Data(privateText.utf8)
    r.chip = Data(privateText.utf8)
    r.error = privateText
    let text = Diagnostics.report(selection, r, phase: .modelStop)
    guard !text.contains(privateText), !text.contains("application.zip"), text.contains("EXE ZIP"),
          text.contains("FORScan As-Built"), text.contains(Release.version) else {
        throw LinkError.issue("Diagnostic report included private details or omitted settings.")
    }
    func expect(_ p: Diagnostics.Phase) throws {
        guard Diagnostics.phase(selection,r) == p else { throw LinkError.issue("Incorrect state for " + p.rawValue) }
    }
    try expect(.modelStop)
    r.fields["faultKind"] = "UnsupportedRegister"
    try expect(.coverage)
    r.error = nil
    try expect(.loader)
    r.fields["appExecuted"] = "1"
    try expect(.noDisplay)
    r.fields["reset"] = "Checkstop"
    try expect(.checkstop)
    r.fields["lcdPopulated"] = "1"
    try expect(.scan)
    r.fields["standby"] = "1"
    try expect(.standby)
    guard Diagnostics.phase(selection, Reading()) == .idle else { throw LinkError.issue("Incorrect idle status") }
    print("PASS boot states and diagnostic report privacy")
}
