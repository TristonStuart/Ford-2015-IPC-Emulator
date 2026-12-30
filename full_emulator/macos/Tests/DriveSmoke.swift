import AppKit

/// Only for the local, opt-in AJ/RH test. Drive the public host protocol
/// and capture the firmware frames produced by two independent boots.
@MainActor
func driveChecks(_ model: Workbench, _ profile: Profile, _ engine: URL,
                 _ window: NSWindow, _ capture: (String) throws -> Void) async throws {
    let previous = model.inputs
    let paused = model.paused
    let page = model.page
    let signalPage = model.signalPage
    defer {
        model.inputs = previous
        model.page = page
        model.signalPage = signalPage
        model.paused = paused
    }
    model.page = 2
    model.signalPage = .drive
    model.paused = false
    window.setContentSize(NSSize(width: 1200, height: 748))
    var car = Inputs(lighting: profile.litPanel)
    car.power = .on
    car.values["belt"] = 1
    car.values["rpm"] = 850
    func boot() throws -> Session {
        let session = try Session(profile: profile, executable: engine)
        _ = try session.exchange(car.initial + ["run 3500"])
        _ = try session.exchange(["set rpm 850", "tap ok", "run 1700"])
        _ = try session.exchange(["tap down", "tap down", "tap right", "run 1900"])
        return session
    }
    let timer = try boot()
    defer { timer.close() }
    model.inputs = car
    model.inputs.power = .running
    func show(_ name: String, _ frame: Reading) async throws {
        guard frame.image != nil, frame.error == nil, frame["resets"] == 0 else {
            throw LinkError.issue("Drive lost scanout or reset")
        }
        model.reading = frame
        try await Task.sleep(nanoseconds: 160_000_000)
        try capture(name)
    }
    _ = try timer.exchange(["tap down", "tap right", "run 1450"])
    _ = try timer.exchange(["tap down", "tap right", "run 1250"])
    _ = try timer.exchange(["tap right", "run 1500"])
    let armed = try timer.exchange(["tap ok", "run 1400"])
    try await show("drive-ready", armed)
    let mid = try timer.exchange([DriveSettings.acceleration.command, "run 3250"])
    guard mid["road"] == 5231, mid["ground"] == 5231, mid["rpm"] == 3325,
        mid["rampLeft"] == 3250, mid["lon"] == 46, mid["m0"] > armed["m0"] else {
        throw LinkError.issue("Unexpected drive interpolation")
    }
    try await show("drive-ramp", mid)
    let end = try timer.exchange(["save", "csv", "run 5500"])
    let repeated = try timer.exchange(["restore", "csv", "run 5500"])
    guard end["rampLeft"] == 0, end["ground"] == 10461, end["rpm"] == 5800,
        end["tick"] == repeated["tick"], end.csv == repeated.csv, end["m0"] > mid["m0"] else {
        throw LinkError.issue("Ramp endpoint or repeat failed")
    }
    try await show("drive-result", end)
    window.setContentSize(NSSize(width: 960, height: 645))
    try await show("drive-compact", end)
    window.setContentSize(NSSize(width: 1200, height: 748))
    timer.close()

    let brake = try boot()
    defer { brake.close() }
    _ = try brake.exchange(["tap down", "tap down", "tap right", "run 1800"])
    _ = try brake.exchange(["tap right", "run 950"])
    _ = try brake.exchange(["tap ok", "run 1300"])
    let cruising = try brake.exchange([DriveSettings.cruise.command, "run 7500"])
    model.inputs.drive = .stopping
    let braking = try brake.exchange([DriveSettings.stopping.command, "run 2200"])
    guard cruising["road"] == 11265, braking["road"] == 5069,
        braking["pedal"] == 1, braking["lon"] == -80, braking["rampBrake"] == 1 else {
        throw LinkError.issue("Unexpected braking inputs")
    }
    try await show("drive-braking", braking)
    let result = try brake.exchange(["run 3500"])
    guard result["pedal"] == 0, result["road"] == 0, result["rpm"] == 850,
        result["m0"] < braking["m0"] else {
        throw LinkError.issue("Brake release failed")
    }
    try await show("drive-brake-result", result)
    print("PASS drive controls, motion checkpoint and virtual braking")
}

/// Exercise the regular desktop request queue, including controls
/// submitted between a worker reply and a manual pause.
@MainActor
func liveDriveChecks(_ model: Workbench) async throws {
    func waitFor(_ label: String, _ condition: () -> Bool) async throws {
        let end = ProcessInfo.processInfo.systemUptime + 6
        while !condition() {
            guard ProcessInfo.processInfo.systemUptime < end else {
                throw LinkError.issue("Timed out on live drive test " + label)
            }
            try await Task.sleep(nanoseconds: 20_000_000)
        }
    }
    model.speed = 1
    model.page = 2
    model.signalPage = .drive
    model.set("speed", 0)
    model.set("rpm", 850)
    model.set("pedal", 0)
    model.inputs.drive = .acceleration
    model.power()
    model.paused = true
    try await waitFor("engine") { model.atPauseBoundary && model.reading["rpm"] == 850 }
    model.startRamp()
    try await waitFor("armed") { model.atPauseBoundary && model.reading["rampLeft"] == 6500 }
    model.paused = false
    try await waitFor("moving") { model.reading["road"] > 1500 && model.reading["rampLeft"] > 0 }
    model.paused = true
    try await waitFor("pause") { model.atPauseBoundary }
    let mid = model.reading
    guard model.inputs.values["speed"] == DriveSettings.mph(mid["road"]),
          model.inputs.values["rpm"] == mid["rpm"] else {
        throw LinkError.issue("Drive sliders were out of sync with worker")
    }
    model.mark()
    try await waitFor("mark") { model.atPauseBoundary && model.reading["saved"] == 1 }
    model.set("ground", 19)
    try await waitFor("ground") {
        model.atPauseBoundary && model.reading["ground"] == DriveSettings.centikph(19)
    }
    model.holdSpeed()
    try await waitFor("hold") { model.atPauseBoundary && model.reading["rampLeft"] == 0 }
    guard model.reading["road"] == mid["road"], model.reading["lon"] == 0 else {
        throw LinkError.issue("Drive hold moved the car or left a temporary input active")
    }
    model.restore()
    try await waitFor("restore") {
        model.atPauseBoundary && model.reading["rampLeft"] == mid["rampLeft"]
            && model.reading["groundAuto"] == 1
    }
    model.set("speed", 30)
    try await waitFor("manual") {
        model.atPauseBoundary && model.reading["road"] == DriveSettings.centikph(30)
            && model.reading["rampLeft"] == 0
    }
    model.inputs.drive = .stopping
    model.startRamp()
    try await waitFor("brake") { model.atPauseBoundary && model.reading["pedal"] == 1 }
    model.power()
    try await waitFor("key off") {
        model.reading["rampLeft"] == 0 && model.reading["rpm"] == 0
            && model.reading["pedal"] == 0 && model.reading["ground"] == 0
    }
    print("PASS live ramp start, pause, manual ground speed, hold, restore, manual override and key-off")
}
