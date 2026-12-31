import AppKit
import SwiftUI

@MainActor
func startTest(_ app: App) {
    let args = CommandLine.arguments
    guard args.count >= 2 else {
        fputs("Expected an output directory.\n", stderr)
        exit(2)
    }
    let dir = URL(fileURLWithPath: args[1], isDirectory: true)
    let model = app.model
    let window = app.window!
    func capture(_ name: String) throws {
        let view = window.contentView!
        view.layoutSubtreeIfNeeded()
        view.displayIfNeeded()
        guard let bmp = view.bitmapImageRepForCachingDisplay(in: view.bounds) else {
            throw LinkError.issue("No backing bitmap")
        }
        view.cacheDisplay(in: view.bounds, to: bmp)
        guard let png = bmp.representation(using: .png, properties: [:]) else {
            throw LinkError.issue("No PNG encoder")
        }
        try png.write(to: dir.appendingPathComponent(name + ".png"), options: .withoutOverwriting)
    }
    Task { @MainActor in
        do {
            var profile = Profile()
            try checkClusterArt()
            try checkDiagnostics()
            try checkFordFiles()
            if args.count > 2 {
                profile = try JSONDecoder().decode(
                    Profile.self, from: Data(contentsOf: URL(fileURLWithPath: args[2])))
            } else {
                profile.boot = .pattern
            }
            var identityTest = Profile()
            identityTest.boot = .reset
            identityTest.pir = "0x20"
            identityTest.pvr = "00010a00"
            identityTest.svr = "0X00001123"
            let decoded = try JSONDecoder().decode(Profile.self, from: JSONEncoder().encode(identityTest))
            guard decoded == identityTest, decoded.timingIssue == nil,
                decoded.arguments.contains("--pvr"), decoded.arguments.contains("00001123") else {
                throw LinkError.issue("Processor profile did not round-trip")
            }
            identityTest.pir = "1ff"
            guard identityTest.timingIssue != nil else {
                throw LinkError.issue("PIR range validation failed")
            }
            model.profile = profile
            window.setContentSize(NSSize(width: 1280, height: 764))
            window.setFrameOrigin(NSPoint(x: -4096, y: -4096))
            window.orderBack(nil)
            func settle() async throws { try await Task.sleep(nanoseconds: 160_000_000) }
            @MainActor func waitForPause() async throws {
                let deadline = ProcessInfo.processInfo.systemUptime + 6
                while !model.atPauseBoundary {
                    guard ProcessInfo.processInfo.systemUptime < deadline else {
                        throw LinkError.issue("Timed out waiting for the paused worker to finish its last exchange.")
                    }
                    try await Task.sleep(nanoseconds: 10_000_000)
                }
            }
            try await settle()
            try capture("off")
            let engine = Bundle.main.executableURL!.deletingLastPathComponent().appendingPathComponent(
                "full_emulator")
            let pipe = try Session(profile: profile, executable: engine)
            defer { pipe.close() }
            model.connected = true
            model.inputs.power = .on
            var current = try pipe.exchange(
                profile.boot == .pattern ? ["run 20"] : model.inputs.initial + ["run 550"])
            model.reading = current
            try await settle()
            try capture("power")
            guard current.fields["workerVersion"] == Release.version else {
                throw LinkError.issue("App and worker release versions differ")
            }
            if profile.boot != .pattern {
                model.gt350 = true
                try await settle()
                try capture("power-gt350")
                model.gt350 = false
            }
            if profile.boot != .pattern {
                current = try pipe.exchange(["run 3000"])
                model.reading = current
                try await settle()
                try capture("prompt")
                current = try pipe.exchange(["tap ok", "run 800"])
                current = try pipe.exchange(["set rpm 800", "run 900"])
                model.inputs.power = .running
                model.reading = current
                try await settle()
                try capture("main")
                current = try pipe.exchange(["tap ok", "tap right", "tap down", "tap down", "run 2400"])
                model.reading = current
                model.log.append(current.traffic)
                try await settle()
                try capture("gauge")
                current = try pipe.exchange([
                    "set speed 9656", "set rpm 4000", "set high 1", "set turn 1", "run 2250",
                ])
                model.reading = current
                guard current["m0"] > 10000, current["m3"] > 15000, current["lamps"] & 256 != 0 else {
                    throw LinkError.issue("Signal outputs failed")
                }
                try await settle()
                try capture("driving")
            }
            if profile.timingMode == .board && profile.boot == .reset {
                guard current["gfxCpuReads"] > 0, current["gfxDmaReads"] > 0,
                    current["gfxBursts"] > 0, current["gfxCpuTicks"] > 0,
                    current["gfxCpuReads"] + current["gfxDmaReads"] == current["graphicsReads"] else {
                    throw LinkError.issue("Mapped graphics accounting did not match completed reads.")
                }
                print("PASS mapped CPU and DMA graphics timing and accounting")
            }
            guard current.image != nil, current.error == nil else {
                throw LinkError.issue("Failed to receive LCD")
            }
            model.gt350 = true
            try await settle()
            try capture("gt350")
            model.page = 1
            try await settle()
            try capture("display")
            model.page = 2
            try await settle()
            try capture("signals")
            model.signalPage = .sensors
            try await settle()
            try capture("sensors")
            model.signalPage = .modules
            model.page = 0
            window.setContentSize(NSSize(width: 960, height: 645))
            try await settle()
            try capture("compact")
            for (name, screen) in [
                ("guide", NSHostingView(rootView: AnyView(ProfileEditor(model: model, selection: Profile(), guide: true)))),
                ("ford-firmware", NSHostingView(rootView: AnyView(FordFilesGuide()))),
                ("diagnostics", NSHostingView(rootView: AnyView(DiagnosticView(snapshot: model.diagnosticSnapshot())))),
                (
                    "firmware",
                    NSHostingView(rootView: AnyView(ProfileEditor(model: model, selection: model.profile)))
                ),
                ("timing", NSHostingView(rootView: AnyView(ProfileEditor(model: model, selection: model.profile, advanced: true)))),
                ("monitor", NSHostingView(rootView: AnyView(Inspector(model: model, log: model.log)))),
            ] {
                let original = window.contentView!
                window.contentView = screen
                window.setContentSize(screen.fittingSize)
                try await settle()
                try capture(name)
                window.contentView = original
            }
            try await inputChecks(profile, engine, pipe, window, dir, capture)
            if profile.boot != .pattern {
                let isolated = try pipe.exchange(["ack 1 0", "run 400"])
                let linked = try pipe.exchange(["save", "ack 1 1", "run 450"])
                let replay = try pipe.exchange(["restore", "ack 1 1", "run 450"])
                guard isolated["ackErr1"] > 0, isolated["tec1"] == 128,
                    linked["tx1"] > isolated["tx1"], linked["tec1"] < isolated["tec1"],
                    replay["tick"] == linked["tick"], replay.traffic == linked.traffic else {
                    throw LinkError.issue("Missing ACK and reconnect checkpoint failed")
                }
                print("PASS CAN ACK loss, reconnect and replay")
                if args.contains("--bus-off") {
                    // First return to a low TEC. Both paths start from
                    // the same run so failures must survive a checkpoint.
                    let healthy = try pipe.exchange(["run 2600"])
                    let failure = try pipe.exchange(["break bus-off@1", "tx-fault 1 1", "run 1000"])
                    guard healthy["tec1"] == 0, failure.fields["stopped"] == "bus-off@1",
                        failure["busOff1"] == 1, failure["offCount1"] == 1,
                        failure["bitErr1"] == 32, failure["txFault1"] == 1 else {
                        throw LinkError.issue("Missing transmit fault or bus-off stop")
                    }
                    model.reading = failure
                    model.log.append(failure.traffic)
                    model.paused = true
                    let original = window.contentView!
                    let monitor = NSHostingView(rootView: Inspector(model: model, log: model.log))
                    window.contentView = monitor
                    window.setContentSize(monitor.fittingSize)
                    try await settle()
                    try capture("bus-off")
                    let recovered = try pipe.exchange(["save", "tx-fault 1 0", "run 600"])
                    let again = try pipe.exchange(["restore", "tx-fault 1 0", "run 600"])
                    guard recovered["tx1"] > failure["tx1"], recovered["busOff1"] == 0,
                        recovered["offResets1"] == 1, recovered["offMcuResets1"] == 0,
                        recovered["resets"] == healthy["resets"], again.traffic == recovered.traffic,
                        again["offExit1"] == recovered["offExit1"] else {
                        throw LinkError.issue("CAN peripheral restart or replay failed")
                    }
                    model.reading = recovered
                    model.log.append(recovered.traffic)
                    model.paused = false
                    try await settle()
                    try capture("bus-recovery")
                    window.contentView = original
                    print("PASS transmit feedback, bus-off stop, firmware FlexCAN reset and replay")
                }
            }
            let logical = try pipe.exchange(["chip logical", "run 0"])
            let physical = try pipe.exchange(["chip physical", "run 0"])
            guard let a = logical.chip, let b = physical.chip, a.count == 2048, b.count == 2048,
                  zip(a, b).allSatisfy({ $0 ^ $1 == 255 }), logical["tick"] == physical["tick"] else {
                throw LinkError.issue("Chip snapshots disagree")
            }
            if profile.boot == .pattern {
                let file = dir.appendingPathComponent("synthetic-logical.bin")
                let copy = ChipCopy(format: .logical, destination: file)
                try copy.save(logical)
                var protected = false
                do { try copy.save(logical) } catch { protected = true }
                guard protected, try Data(contentsOf: file) == a else {
                    throw LinkError.issue("Snapshot was overwritten")
                }
            }
            let array = try pipe.exchange(["chip dflash", "csv", "run 0"])
            guard let userData = array.chip, array.fields["chipFormat"] == "DataFlash",
                userData.count == 65_536, array.csv != nil else {
                throw LinkError.issue("Bad data flash or CSV framing")
            }
            if profile.boot == .pattern {
                let file = dir.appendingPathComponent("synthetic-user-data.bin")
                let copy = ChipCopy(format: .dataFlash, destination: file)
                try copy.save(array)
                guard try Data(contentsOf: file) == Data(repeating: 255, count: 65_536) else {
                    throw LinkError.issue("Incorrect blank data flash")
                }
            }
            print("PASS 64 KiB data flash and CSV boundary")
            print("PASS chip polarity and snapshot timing")
            let boundary = try pipe.exchange(["devices on", "history 48", "break scan", "run 60"])
            let one = try pipe.exchange(["step 1"])
            guard boundary.fields["stopped"] == "scan", boundary.fields["recent"] != nil,
                one["ops"] == boundary["ops"] + 1, one.fields["stopped"] == nil else {
                throw LinkError.issue("Processor stop or step failed")
            }
            model.reading = boundary
            model.paused = true
            let original = window.contentView!
            let screen = NSHostingView(rootView: ProcessorView(model: model))
            window.contentView = screen
            window.setContentSize(screen.fittingSize)
            try await settle()
            try capture("processor")
            let events = NSHostingView(rootView: ProcessorView(model: model, page: .events))
            window.contentView = events
            window.setContentSize(events.fittingSize)
            try await settle()
            try capture("events")
            let samples = DeviceSnapshot(boundary)
            guard Set(samples.rows.map(\.group)) == Set(DeviceGroup.allCases),
                samples.rows.count == samples.values.count, samples.values["ADC_CDR71"] != nil,
                samples.values["ADC_CDR42"] == nil, samples.values["RGM_FERD"] != nil else {
                throw LinkError.issue("Device register layout is missing or inconsistent")
            }
            for (key, group) in [("inputs", DeviceGroup.inputs), ("timers", .timers), ("can", .can)] {
                let registers = NSHostingView(rootView: ProcessorView(model: model, page: .devices, deviceGroup: group))
                window.contentView = registers
                window.setContentSize(registers.fittingSize)
                try await settle()
                try capture("devices-" + key)
            }
            try samples.csv(comparedTo: nil).write(to: dir.appendingPathComponent("devices.csv"),
                options: .withoutOverwriting)
            print("PASS read-only device layout", samples.rows.count)
            guard !boundary.events.isEmpty, boundary.events.contains(where: {
                $0.kind == "LCD" && $0.reason == "Populated"
            }) else { throw LinkError.issue("Missing event history in processor window") }
            try boundary.eventCSV.write(to: dir.appendingPathComponent("events.csv"),
                options: .withoutOverwriting)
            window.contentView = original
            print("PASS processor stop, history and single step")
            print("PASS Mac window and Rust session. Scan", current["scans"])
            pipe.close()

            if args.contains("--events-check") && profile.boot == .reset {
                var strict = profile
                strict.coverage = .strict
                strict.canLog = nil
                let early = try Session(profile: strict, executable: engine)
                defer { early.close() }
                let issue = try early.exchange(["devices on", "break 0x884ee", "step 2000000"])
                let reference = DeviceSnapshot(issue)
                let result = try early.exchange(["break reset", "step 1"])
                guard issue["appExecuted"] == 1, result["appExecuted"] == 0,
                      Diagnostics.phase(strict, result) == .checkstop else {
                    throw LinkError.issue("Strict reset must clear application evidence.")
                }
                let report = DiagnosticSnapshot(title: Diagnostics.Phase.checkstop.rawValue,
                    note: Diagnostics.note(.checkstop, profile: strict, reading: result),
                    report: Diagnostics.report(strict, result, phase: .checkstop))
                let diag = NSHostingView(rootView: DiagnosticView(snapshot: report))
                window.contentView = diag
                window.setContentSize(diag.fittingSize)
                try await settle()
                try capture("checkstop-report")
                let reset = DeviceSnapshot(result)
                guard reference.values["RGM_FES"] == 0, reset.values["RGM_FES"] == 8,
                    reference.values["GATE_EMIOS0"] == 1, reference.values["GATE_EMIOS1"] == 1,
                    reference.values["EMIOS0_MCR"] == 0, reference.tick == reset.tick,
                    issue["pc"] == 0x884ee, result["pc"] == 8 else {
                    throw LinkError.issue("Device comparison did not bracket the issuing store")
                }
                guard let stop = result.events.last(where: { $0.kind == "Checkstop" }),
                    stop.value == 0xc3fa0020, stop.instruction == 0x884ee, stop.pc == 8,
                    result.events.contains(where: { $0.kind == "Reset" && $0.reason == "Checkstop" })
                else { throw LinkError.issue("Missing checkstop timeline") }
                model.reading = result
                let view = NSHostingView(rootView: ProcessorView(model: model, page: .events))
                window.contentView = view
                window.setContentSize(view.fittingSize)
                try await settle()
                try capture("events-reset")
                let devices = NSHostingView(rootView: ProcessorView(model: model, page: .devices, devicePin: reference))
                window.contentView = devices
                window.setContentSize(devices.fittingSize)
                try await settle()
                try capture("devices-reset")
                try reset.csv(comparedTo: reference).write(to: dir.appendingPathComponent("devices-reset.csv"),
                    options: .withoutOverwriting)
                print("PASS separate device values before and after reset")
                window.contentView = original
                try result.eventCSV.write(to: dir.appendingPathComponent("events-reset.csv"),
                    options: .withoutOverwriting)
                print("PASS separate checkstop address, fault PC and resumed PC")
            }

            if args.contains("--drive") && profile.boot == .reset {
                try await driveChecks(model, profile, engine, window, capture)
            }

            if args.contains("--sensors") && profile.boot == .reset {
                let gauge = try Session(profile: profile, executable: engine)
                defer { gauge.close() }
                var car = Inputs()
                car.power = .on
                _ = try gauge.exchange(car.initial + ["run 3600"])
                _ = try gauge.exchange(["set rpm 850", "set belt 1", "tap ok", "run 1900"])
                let initial = try gauge.exchange(["tap right", "tap down", "tap down", "run 2750"])
                _ = try gauge.exchange(["save", "run 0"])
                model.page = 2
                model.signalPage = .sensors
                model.paused = false
                car.power = .running
                car.sensors.pressure = -600
                car.sensors.temperatures["head"] = 80
                let vacuum = try gauge.exchange(car.sensors.commands + ["run 1600"])
                guard initial["headC"] == 95, vacuum["headC"] == 80, vacuum["boost"] == -600 else {
                    throw LinkError.issue("Independent PCM inputs failed")
                }
                model.inputs = car
                model.reading = vacuum
                try await settle()
                try capture("sensor-vacuum")
                car.sensors.oilLow = true
                _ = try gauge.exchange(["set rpm 2200", "run 2600"])
                let warning = try gauge.exchange(car.sensors.commands + ["run 5000"])
                guard warning.image != nil, warning["oilLow"] == 1 else {
                    throw LinkError.issue("Low pressure input failed")
                }
                model.inputs = car
                model.reading = warning
                try await settle()
                try capture("sensor-warning")
                car.sensors = SensorInputs()
                car.sensors.temperatures["oil"] = 20
                car.sensors.temperatures["trans"] = 55
                car.sensors.supply = 690
                let down = Array(repeating: "tap down", count: 7)
                let info = try gauge.exchange(["restore"] + car.sensors.commands + down + ["run 4800"])
                guard info.image != nil, info["headC"] == 95, info["oilC"] == 20, info["transC"] == 55 else {
                    throw LinkError.issue("Sensor checkpoint or manual temperatures failed")
                }
                model.inputs = car
                model.reading = info
                try await settle()
                try capture("sensor-voltage")
                let dark = try gauge.exchange(["analog 36 350", "run 2400"])
                let back = try gauge.exchange(["analog 36 600", "run 3800"])
                guard dark.image == nil, dark["hz"] > 0, back.image != nil,
                    back["resets"] == info["resets"] else {
                    throw LinkError.issue("Expected panel suspension and recovery with the CPU running")
                }
                model.inputs = Inputs()
                model.signalPage = .modules
                model.page = 0
                print("PASS PCM gauge inputs, low pressure, supply loss and scan recovery")
            }
            if args.contains("--lighting") && profile.boot == .reset {
                var illuminated = profile
                illuminated.i2cMode = .leds
                let ledSession = try Session(profile: illuminated, executable: engine)
                defer { ledSession.close() }
                model.profile = illuminated
                model.page = 0
                model.paused = false
                model.gt350 = false
                window.setContentSize(NSSize(width: 1200, height: 732))
                var car = Inputs()
                car.power = .on
                _ = try ledSession.exchange(car.initial + ["run 3600"])
                _ = try ledSession.exchange(["set rpm 850", "set belt 1", "set parking 1", "tap ok", "run 1800"])
                car.power = .running
                car.values["parking"] = 1
                car.values["rpm"] = 850
                car.values["belt"] = 1
                model.inputs = car
                let original = try ledSession.exchange([
                    "tap up", "tap right", "tap down", "tap right", "tap right", "run 3300"
                ])
                guard original["nacks"] == 0, original["ledGroup0"] == 120, original["red0"] > 0,
                    original["blue0"] > original["green0"] else {
                    throw LinkError.issue("Expected the local lighting reference with a purple gauge setting.")
                }
                model.reading = original
                try await settle()
                try capture("color-initial")
                _ = try ledSession.exchange(["save", "run 0"])
                let commands = [
                    ("blue", ["tap down", "tap ok"]),
                    ("white", ["tap up", "tap up", "tap ok"]),
                    ("red", ["tap down", "tap down", "tap down", "tap ok"]),
                    ("green", ["tap up", "tap ok"]),
                    ("ice", ["tap up", "tap up", "tap up", "tap ok"]),
                ]
                for (name, keys) in commands {
                    let changed = try ledSession.exchange(["restore"] + keys + ["run 3000"])
                    guard changed.image != nil, changed["nacks"] == 0 else {
                        throw LinkError.issue("Lighting test lost the display or a device.")
                    }
                    for index in 0...1 {
                        let light = PanelLighting.Face(changed, index: index)
                        let ok: Bool
                        switch name {
                        case "white": ok = light.white > 0 && light.red + light.green + light.blue == 0
                        case "red": ok = light.red > 0 && light.green + light.blue == 0
                        case "blue": ok = light.blue > 2 * light.green && light.red == 0
                        case "green": ok = light.green > 2 * light.blue && light.red == 0
                        default: ok = light.blue > 0 && light.green > 0 && light.white == 0
                        }
                        guard ok else { throw LinkError.issue("Unexpected drive for " + name) }
                    }
                    model.reading = changed
                    try await settle()
                    try capture("color-" + name)
                    if name == "blue" {
                        let dim = try ledSession.exchange(["set nightLevel 1", "run 900"])
                        guard dim["ledGroup0"] == 4, dim["blue1"] < changed["blue1"] else {
                            throw LinkError.issue("Dimmer response failed")
                        }
                        model.reading = dim
                        try await settle()
                        try capture("color-dim")
                    }
                }
                print("PASS firmware color menu, separate white PWM, both RGB drivers and BCM dimmer")
                try await checkMyColor(model, ledSession, window, capture)
                model.profile = profile
            }
            if args.contains("--power-cycle") && profile.boot == .reset {
                let cycle = try Session(profile: profile, executable: engine)
                defer { cycle.close() }
                model.profile = profile
                model.paused = false
                model.page = 0
                model.gt350 = false
                window.setContentSize(NSSize(width: 1200, height: 732))
                var car = Inputs()
                car.power = .on
                _ = try cycle.exchange(car.initial + ["run 4500"])
                let started = try cycle.exchange(["set rpm 800", "set belt 1", "run 3500"])
                let sleeping = try cycle.exchange([
                    "set rpm 0", "set ignition 0", "break standby", "run 150000"
                ])
                guard sleeping["standby"] == 1, sleeping["hz"] == 0,
                    sleeping.image == nil, sleeping.fields["stopped"] == "standby" else {
                    throw LinkError.issue("This profile did not reach standby within the test interval.")
                }
                let quiet = try cycle.exchange(["save", "run 300000"])
                guard quiet["ops"] == sleeping["ops"], quiet["scans"] == sleeping["scans"],
                    quiet["resets"] == sleeping["resets"] else {
                    throw LinkError.issue("Unexpected activity during standby")
                }
                model.reading = quiet
                model.inputs = Inputs()
                try await settle()
                try capture("standby")
                let wake = try cycle.exchange(["set ignition 1", "break reset", "run 200"])
                guard wake.fields["reset"] == "StandbyWake", wake["wakeFlags"] == 32,
                    wake["ops"] == quiet["ops"] else {
                    throw LinkError.issue("Expected a CAN1 wake reset before the next instruction")
                }
                let resumed = try cycle.exchange(["set rpm 800", "run 8200"])
                guard resumed.image != nil, resumed["m3"] == started["m3"],
                    resumed["m0"] == started["m0"], resumed["scans"] > quiet["scans"] else {
                    throw LinkError.issue("The panel or motors did not recover")
                }
                model.inputs.power = .running
                model.reading = resumed
                try await settle()
                try capture("resumed")
                print("PASS firmware standby, five-minute hold, WKUP5 wake, panel and motor recovery")
            }
            if args.count > 3 && !args[3].hasPrefix("--") && profile.boot == .reset {
                var recording = profile
                recording.canLog = args[3]
                recording.mixCAN = false
                model.profile = recording
                let input = try Session(profile: recording, executable: engine)
                defer { input.close() }
                let mid = try input.exchange(["set selector -1", "run 3200"])
                let result = try input.exchange(["save", "run 1800"])
                let repeated = try input.exchange(["restore", "run 1800"])
                guard mid["simCAN"] == 0, mid["released1"] > 0,
                    mid["released1"] < mid["logged1"], result["released1"] == result["logged1"],
                    result["logExcluded"] > 0, result["tx1"] > 0,
                    result.traffic == repeated.traffic, result.image != nil else {
                    throw LinkError.issue("Recorded CAN verification failed")
                }
                model.inputs.power = .on
                model.reading = result
                model.page = 0
                model.gt350 = false
                window.setContentSize(NSSize(width: 1200, height: 732))
                try await settle()
                try capture("replay-gauge")
                model.page = 2
                try await settle()
                try capture("replay")
                let settings = NSHostingView(rootView: ProfileEditor(
                    model: model, selection: recording, advanced: true))
                window.contentView = settings
                window.setContentSize(settings.fittingSize)
                try await settle()
                try capture("replay-settings")
                window.contentView = original
                model.page = 0
                print("PASS external CAN recording, firmware response and repeat from checkpoint")
            }
            model.disconnect()
            model.profile = profile
            model.beginClock()
            let logFile = dir.appendingPathComponent("live-can.csv")
            try model.record(to: logFile)
            model.power()
            if profile.boot == .pattern {
                model.send(bus: 0, format: "s", id: "100", data: "1122")
            }
            for _ in 0..<120 {
                if model.reading.ms > (profile.boot == .pattern ? 40 : 3400) { break }
                try await Task.sleep(nanoseconds: 50_000_000)
            }
            guard model.reading.image != nil else { throw LinkError.issue("Live worker did not start") }
            guard model.recorder != nil && model.reading.capturedRows > 0 else {
                throw LinkError.issue("Live capture did not receive any rows.")
            }
            try capture("recording")
            model.monitor = true
            try await settle()
            let assembled = try await serialCheck(model) {
                model.monitor = false
                try await settle()
                let original = window.contentView!
                let mounted = NSHostingView(rootView: Inspector(model: model, log: model.log, filter: "Adapter"))
                window.contentView = mounted
                window.setContentSize(mounted.fittingSize)
                try await settle()
                try capture("adapter-route")
                window.contentView = original
            }
            model.monitor = false
            model.paused = true
            try await waitForPause()
            let rowCount = model.reading.capturedRows
            model.stopRecording()
            for _ in 0..<60 {
                if model.savedRecording?.url == logFile { break }
                try await Task.sleep(nanoseconds: 20_000_000)
            }
            let report = try String(contentsOf: logFile, encoding: .utf8)
            let lines = report.split(separator: "\n")
            if profile.boot != .pattern {
                try checkSerialRecording(lines, assembled: assembled)
            }
            print("Recording rows in final snapshot, writer and CSV", rowCount,
                  model.savedRecording?.rows ?? -1, lines.count - 1)
            guard rowCount == model.savedRecording?.rows,
                lines.count == rowCount + 1, lines.first?.hasPrefix("start_tick,end_tick") == true,
                lines.dropFirst().allSatisfy({ !$0.hasPrefix("start_tick") }),
                profile.boot == .pattern || rowCount > 1200 else {
                throw LinkError.issue("Live CAN capture length or header mismatch")
            }
            let another = dir.appendingPathComponent("pause-header.csv")
            try model.record(to: another)
            try await waitForPause()
            model.stopRecording()
            for _ in 0..<60 {
                if model.savedRecording?.url == another { break }
                try await Task.sleep(nanoseconds: 20_000_000)
            }
            guard model.savedRecording?.url == another, model.savedRecording?.rows == 0,
                try String(contentsOf: another, encoding: .utf8).split(separator: "\n").count == 1 else {
                throw LinkError.issue("Recording while paused must produce just the header")
            }
            print("PASS live recording with", rowCount, "unfiltered rows and one CSV header")
            if let sheet=window.attachedSheet{window.endSheet(sheet)}
            if args.contains("--drive") && profile.boot == .reset {
                try await liveDriveChecks(model)
            }
            model.disconnect()
            guard FR33VirtualPort.active()?.pid != getpid() else {
                throw LinkError.issue("Virtual port was not released")
            }
            // The test uses a hidden accessory window. Terminate the
            // harness directly after verifying cleanup of the live session.
            print("PASS session and PTY cleanup")
            exit(0)
        } catch {
            fputs("Mac test failed: \(error)\n", stderr)
            exit(1)
        }
    }
}
