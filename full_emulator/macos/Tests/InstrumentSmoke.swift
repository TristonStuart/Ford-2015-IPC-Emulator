import AppKit
import SwiftUI

func checkClusterArt() throws {
    let gt = DialScale(speed: false, gt350: false)
    let shelby = DialScale(speed: false, gt350: true)
    let mph = DialScale(speed: true, gt350: true)
    guard gt.redline == 75, shelby.redline == 100, shelby.divisions == 18,
        shelby.angle(at: 16) < shelby.redline, shelby.angle(at: 17) > shelby.redline,
        shelby.angle(at: 18) == 120, mph.divisions == 20
    else {
        throw LinkError.issue("Printed red zone or half-step graduations have shifted.")
    }
    guard Telltale.allCases.count == 13, Telltale.fog.center.x > 1008,
        Telltale.high.center.x < 300, Telltale.pressure.center.y < 330,
        Telltale.engine.center.y > 330, Telltale.left.center.y == Telltale.row,
        Telltale.left.center.x + Telltale.right.center.x == 1600
    else {
        throw LinkError.issue("The reference lamp positions or selector row have moved.")
    }

    var saved = Profile()
    guard saved.i2cMode == .leds, saved.arguments.contains("--led-pair") else {
        throw LinkError.issue("Profiles without a lighting choice need the desktop default.")
    }
    for mode in [Profile.I2CMode.open, .fixtures, .leds] {
        saved.i2cMode = mode
        let read = try JSONDecoder().decode(Profile.self, from: JSONEncoder().encode(saved))
        guard read.i2cMode == mode, read.arguments.contains("--led-pair") == (mode == .leds) else {
            throw LinkError.issue("The lighting default replaced an explicit profile choice.")
        }
    }
    saved.boot = .pattern
    guard !saved.arguments.contains("--led-pair") else {
        throw LinkError.issue("Synthetic LCD attached the vehicle lighting profile.")
    }
    print("PASS GT and GT350 scales, lamp anchors and lighting profile selection")
}

@MainActor
func checkMyColor(
    _ model: Workbench, _ worker: Session, _ window: NSWindow,
    _ capture: (String) throws -> Void
) async throws {
    // Private AJ/RH test. Restore the caller's Gauge Color checkpoint on Purple.
    let original = model.reading
    let inputs = model.inputs
    let face = model.gt350
    let size = window.contentView!.bounds.size
    defer {
        model.gt350 = face
        model.reading = original
        model.inputs = inputs
        window.setContentSize(size)
    }
    func show(_ frame: Reading, _ name: String, shelby: Bool = false) async throws {
        model.reading = frame
        model.gt350 = shelby
        try await Task.sleep(nanoseconds: 160_000_000)
        try capture(name)
    }
    let purple = try worker.exchange(["restore", "run 0"])
    guard purple["ambientColor"] == 4, purple["gaugeColor"] == 4 else {
        throw LinkError.issue("Expected two independent Purple requests on the reference profile.")
    }
    model.inputs.values["parking"] = 1
    try await show(purple, "shelby-idle", shelby: true)
    // The same stored Purple selection must yield white drivers in
    // daylight and separate RGB drivers at night.
    let day = try worker.exchange(["set parking 0", "run 2000"])
    func assertDay(_ reading: Reading, _ code: Int) throws {
        guard let lamps = PanelLighting(reading), reading["panelCode"] == code,
            reading["gaugeColor"] == 4, reading["ambientColor"] == 4,
            CabinLight(frame: reading, active: true, panel: lamps) == nil
        else {
            throw LinkError.issue("Unexpected ambient light or missing stored color in Day.")
        }
        for face in [lamps.left, lamps.right] {
            guard face.white > 0, face.red + face.green + face.blue == 0 else {
                throw LinkError.issue("Daylight did not switch the guest to white PWM.")
            }
        }
    }
    try assertDay(day, 18)
    model.inputs.values["parking"] = 0
    try await show(day, "daylight")
    let dayHost = window.contentView!
    let panelDay = NSHostingView(rootView: MyColorPanel(model: model))
    window.contentView = panelDay
    window.setContentSize(panelDay.fittingSize)
    try await Task.sleep(nanoseconds: 160_000_000)
    try capture("day-controls")
    window.contentView = dayHost
    window.setContentSize(size)
    let dimDay = try worker.exchange(["set dayLevel 1", "run 1600"])
    try assertDay(dimDay, 13)
    guard dimDay["white0"] < day["white0"], dimDay["white1"] < day["white1"],
        PanelLighting.Face(dimDay, index: 0).ink() != PanelLighting.Face(day, index: 0).ink()
    else {
        throw LinkError.issue("Daylight brightness was clipped.")
    }
    model.inputs.values["dayLevel"] = 1
    try await show(dimDay, "dim-day")
    let forced = try worker.exchange(["set panelMode day", "set parking 1", "run 1600"])
    try assertDay(forced, 13)
    let night = try worker.exchange(["set panelMode auto", "run 1900"])
    guard night["panelCode"] == 12, PanelLighting(night) == PanelLighting(purple),
        CabinLight(frame: night, active: true, panel: PanelLighting(night)) != nil
    else {
        throw LinkError.issue("Automatic night lighting did not restore the selected colors.")
    }
    model.inputs.values["dayLevel"] = 6
    model.inputs.values["parking"] = 1
    try await show(night, "night")
    _ = try worker.exchange(["restore", "run 0"])
    print("PASS automatic day/night, forced daylight, white brightness, and MyColor restoration")
    let orange = try worker.exchange(["tap down", "tap down", "tap ok", "run 2900"])
    guard orange["gaugeColor"] == 6, orange["ambientColor"] == 4, orange["red0"] > orange["green0"] else {
        throw LinkError.issue("Gauge and ambient color requests were coupled.")
    }
    try await show(orange, "color-orange", shelby: true)

    let cabin = try worker.exchange([
        "restore", "tap left", "tap down", "tap right", "tap down", "tap down",
        "tap right", "tap down", "tap ok", "run 5200",
    ])
    guard cabin["gaugeColor"] == 4, cabin["ambientColor"] == 5,
        PanelLighting(cabin) == PanelLighting(purple), cabin["ambientLow"] == 0
    else {
        throw LinkError.issue("The cabin command affected the instrument drivers.")
    }
    try await show(cabin, "ambient-blue")
    let main = window.contentView!
    let panel = NSHostingView(rootView: MyColorPanel(model: model))
    window.contentView = panel
    window.setContentSize(panel.fittingSize)
    try await Task.sleep(nanoseconds: 160_000_000)
    try capture("mycolor-panel")
    window.contentView = main
    window.setContentSize(size)
    let low = try worker.exchange(["tap left", "tap up", "tap right", "tap down", "tap ok", "run 3600"])
    guard low["ambientLow"] == 1, low["ambientColor"] == 5, low["ledGroup0"] == 120 else {
        throw LinkError.issue("The two dimming controls were coupled.")
    }
    try await show(low, "ambient-low")
    let off = try worker.exchange(["tap left", "tap up", "tap ok", "run 2700"])
    guard off.fields["ambientColor"] == "0",
        CabinLight(frame: off, active: true, panel: PanelLighting(off)) == nil
    else {
        throw LinkError.issue("Ambient Light off still lit a cabin preview.")
    }
    try await show(off, "ambient-off")

    let high = try worker.exchange(["restore", "set speed 9656", "set rpm 6800", "run 2700"])
    guard high["red0"] > purple["red0"], high["blue0"] == 0, high["green0"] == 0,
        high["gaugeColor"] == 4, high["blue1"] == purple["blue1"], high["red1"] == purple["red1"]
    else {
        throw LinkError.issue("Did not see the firmware's tach-only warning.")
    }
    try await show(high, "tach-alert")
    let back = try worker.exchange(["set rpm 2100", "run 2400"])
    guard PanelLighting(back) == PanelLighting(purple) else {
        throw LinkError.issue("The tach did not return to its prior drive levels.")
    }

    var lamps = try worker.exchange(["set high 1", "set fog 1", "set turn 3", "run 1000"])
    for _ in 0..<12 {
        if lamps["lamps"] & 0x1f00 == 0x1f00 { break }
        lamps = try worker.exchange(["run 110"])
    }
    guard lamps["lamps"] & 0x1f00 == 0x1f00 else {
        throw LinkError.issue("Did not observe both turn arrows and the three exterior telltales.")
    }
    try await show(lamps, "exterior-gt")
    try await show(lamps, "exterior-gt350", shelby: true)
    print("PASS cabin color, ambient dim and off, tach-only alert, both arrows and exterior lamps")
}
