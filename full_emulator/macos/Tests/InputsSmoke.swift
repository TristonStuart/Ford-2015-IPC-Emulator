import AppKit
import SwiftUI

@MainActor
func checkFordFiles() throws {
    // Do not open a browser or replace the user's clipboard in a smoke test.
    let board = NSPasteboard.withUniqueName()
    defer { board.releaseGlobally() }
    let expected = ["FR33-14C026-AK", "FR33-14C088-RJ"]
    guard FordFiles.portal.absoluteString == "https://www.motorcraftservice.com/Calibration",
          FordFiles.Slot.allCases.map(\.rawValue) == ["Application", "Graphics"],
          FordFiles.Slot.allCases.map(\.id) == expected else {
        throw LinkError.issue("Calibration URL or reference pair changed.")
    }
    for slot in FordFiles.Slot.allCases {
        guard slot.copy(to: board), board.string(forType: .string) == slot.id else {
            throw LinkError.issue("Could not copy a bare calibration ID.")
        }
    }
    print("PASS Ford portal, both slot labels and IDs on a private pasteboard")
}

@MainActor
func inputChecks(_ selection: Profile, _ app: URL, _ session: Session,
                 _ window: NSWindow, _ directory: URL, _ capture: (String) throws -> Void) async throws {
    var example = Profile()
    example.boot = .application
    example.exe = "example.zip"
    example.setEEPROMFile("private-file.abt")
    example.useGTExample()
    let stored = try JSONEncoder().encode(example)
    let saved = try JSONDecoder().decode(Profile.self, from: stored)
    guard saved.memory == .gtExample, saved.eeprom.isEmpty, saved == example,
          !String(decoding: stored, as: UTF8.self).contains("private-file"),
          saved.arguments.contains("--eeprom-example"), saved.arguments.contains("gt"),
          !saved.arguments.contains("--eeprom-logical"), !saved.arguments.contains("--as-built"),
          Diagnostics.report(saved, Reading(), phase: .idle).contains("GT example") else {
        throw LinkError.issue("GT sample profile did not round-trip independently of its prior file.")
    }
    example.setEEPROMFile("raw.bin")
    guard example.memory == .logical, example.arguments.contains("--eeprom-logical") else {
        throw LinkError.issue("Selecting a dump did not leave sample mode.")
    }
    example.useGTExample()
    example.setEEPROMFile("")
    guard example.memory == .logical, !example.arguments.contains("--eeprom-example") else {
        throw LinkError.issue("The cleared EEPROM still selected the GT sample.")
    }
    print("PASS opt-in GT sample, profile persistence, file replacement and clear")
    let input = InputCheck()
    let original = window.contentView!
    let size = original.frame.size
    let before = try session.exchange(["run 0"])
    defer {
        input.cancel()
        window.contentView = original
        window.setContentSize(size)
    }
    func examine(_ p: Profile, name: String) async throws {
        input.run(p, executable: app)
        let end = ProcessInfo.processInfo.systemUptime + 12
        while input.report == nil && input.failure == nil {
            guard ProcessInfo.processInfo.systemUptime < end else {
                throw LinkError.issue("Input check timed out")
            }
            try await Task.sleep(nanoseconds: 20_000_000)
        }
        let view = NSHostingView(rootView: InputCheckView(check: input, selection: p, confirm: {}))
        window.contentView = view
        window.setContentSize(view.fittingSize)
        try await Task.sleep(nanoseconds: 125_000_000)
        try capture(name)
        window.contentView = original
    }
    try await examine(selection, name: "input-report")
    guard let report = input.report, report.rows.count == 6,
        report.rows[0].length == 32768, report.buses.count == 2 else {
        throw LinkError.issue(input.failure ?? "Missing PBL or CAN input report")
    }
    let bad = directory.appendingPathComponent("invalid-synthetic.zip")
    try Data([0x50, 0x4b, 3, 4]).write(to: bad, options: .withoutOverwriting)
    var invalid = Profile()
    invalid.pbl = bad.path
    try await examine(invalid, name: "input-error")
    guard input.failure?.contains("ZIP directory") == true, input.report == nil else {
        throw LinkError.issue("Invalid ZIP did not produce an import failure")
    }
    let args = CommandLine.arguments
    if let index = args.firstIndex(of: "--check-zip"), index + 3 < args.count,
       selection.boot == .reset {
        var zip = Profile()
        zip.boot = .application
        zip.coverage = .slots
        zip.exe = args[index+1]
        zip.graphics = args[index+2]
        zip.eeprom = args[index+3]
        zip.memory = .asBuilt
        try await examine(zip, name: "input-zip")
        guard let report = input.report, report.rows[0].source == "Erased",
            report.rows[1].source == "ZIP/VBF", report.rows[2].source == "ZIP/VBF",
            report.rows[3].source == "As-Built", report.rows[1].length == 1_015_808 else {
            throw LinkError.issue(input.failure ?? "Unexpected ZIP or As-Built profile report")
        }
        let second = try Session(profile: zip, executable: app)
        defer { second.close() }
        let result = try second.exchange(["run 4000"])
        guard result.image != nil, result.error == nil, result["resets"] == 0, result["appExecuted"] == 1, Diagnostics.phase(zip, result) == .scan else {
            throw LinkError.issue("Could not boot the selected application-only ZIP pair")
        }
        print("PASS ZIP pair, As-Built and independent application-only scanout")
        // Repeat the documented first run with only the two selected ZIPs.
        var bare = Profile()
        bare.boot = .application
        bare.exe = zip.exe
        bare.graphics = zip.graphics
        guard bare.coverage == .strict else { throw LinkError.issue("Unexpected hardware default") }
        bare.coverage = .slots
        let twoFiles = try Session(profile: bare, executable: app)
        defer { twoFiles.close() }
        let prompt = try twoFiles.exchange(["run 5100"])
        let menu = try twoFiles.exchange(["tap ok", "run 1400"])
        guard prompt.error == nil, menu.error == nil, prompt["appExecuted"] == 1,
              prompt["lcdPopulated"] == 1, menu["lcdPopulated"] == 1, menu["resets"] == 0,
              let first = prompt.image?.dataProvider?.data, let next = menu.image?.dataProvider?.data,
              !CFEqual(first, next) else {
            throw LinkError.issue("The ZIP-only example did not reach an interactive screen.")
        }
        print("PASS application and graphics ZIPs alone, startup prompt and OK response")

        var gt = bare
        gt.useGTExample()
        try await examine(gt, name: "input-gt")
        guard let row = input.report?.rows.first(where: { $0.id == "EEPROM" }),
              row.source == "GT-example", row.length == 2048 else {
            throw LinkError.issue("The built-in GT EEPROM did not reach input review.")
        }
        let editor = NSHostingView(rootView: ProfileEditor(model: Workbench(), selection: gt))
        window.contentView = editor
        window.setContentSize(editor.fittingSize)
        try await Task.sleep(nanoseconds: 150_000_000)
        try capture("gt-example")
        window.contentView = original
        let demo = try Session(profile: gt, executable: app)
        defer { demo.close() }
        let lit = try demo.exchange(["mycolor on", "set dimmer 12", "set parking 1", "run 5100"])
        guard lit["lcdPopulated"] == 1, lit["resets"] == 0, lit["gaugeColor"] == 4,
              lit["ambientColor"] == 4, lit["ambientLow"] == 0 else {
            throw LinkError.issue("GT sample did not restore both Purple selections.")
        }
        print("PASS GT EEPROM on AK/RJ with both Purple selections")
        var paired = zip
        paired.boot = .reset
        paired.pbl = selection.pbl
        let noEntry = try Session(profile: paired, executable: app)
        defer { noEntry.close() }
        let waiting = try noEntry.exchange(["run 5050"])
        guard waiting.error == nil, waiting["appExecuted"] == 0,
              Diagnostics.phase(paired, waiting) == .loader else {
            throw LinkError.issue("Expected no application entry with this PBL and ZIP pair")
        }
        print("PASS PBL path with no application entry and no automatic fallback")
    }
    let after = try session.exchange(["run 0"])
    guard before["ops"] == after["ops"], before["tick"] == after["tick"] else {
        throw LinkError.issue("Checking files advanced the original session")
    }
    print("PASS profile check, incomplete archive feedback and existing session isolation")
}
