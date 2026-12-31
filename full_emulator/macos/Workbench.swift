import AppKit
import SwiftUI
import UniformTypeIdentifiers

enum Power: String {
    case off = "Ignition off"
    case on = "Ignition on"
    case running = "Engine running"
    var next: Self { self == .off ? .on : self == .on ? .running : .off }
}

struct Inputs {
    var panelMode = PanelMode.auto
    var dayControls: Bool {
        panelMode == .day || (panelMode == .auto && values["parking"] == 0)
    }
    var power = Power.off
    var sensors = SensorInputs()
    var drive = DriveSettings()
    var values: [String: Int] = [
        "rpm": 800, "speed": 0, "coolant": 90, "intake": 25, "afr": 147, "consumption": 100,
        "turn": 0, "lat": 0, "lon": 0, "lf": 220, "rf": 225, "lr": 235, "rr": 230, "selector": -1,
        "hood": 0, "driver": 0, "passenger": 0, "parking": 0, "fog": 0, "high": 0,
        "belt": 0, "parkbrake": 0, "brake": 0, "absfault": 0, "slip": 0, "airbag": 0, "stability": 0,
        "pedal": 0, "mil": 0, "readiness": 1, "charging": 1,
        "pcm": 1, "bcm": 1, "sccm": 1, "abs": 1, "rcm": 1,
        "quietAfter": 10000,
        "holdDimmer": 0, "dayLevel": 6, "nightLevel": 12,
        "ground": -1, "speedStatus": 1, "pedalStatus": 1,
    ]
    func command(_ key: String) -> String {
        var v = values[key, default: 0]
        if key == "rpm" && power != .running { v = 0 }
        if key == "ground" && v < 0 { return "set ground auto" }
        if key == "speed" || key == "ground" { v = DriveSettings.centikph(v) }
        return "set \(key) \(v)"
    }
    var initial: [String] {
        ["set ignition \(power == .off ? 0 : 1)"] + values.keys.sorted().map(command) + [panelMode.command] + sensors.commands
    }
}

@MainActor
final class MonitorLog: ObservableObject {
    // [OBSERVER HOST-02] A scrolling display window only. The full session CSV is written by the CLI.
    @Published var rows = [String]()
    private var batch = [String]()
    private var last = 0.0
    func append(_ sample: [String]) {
        batch.append(contentsOf: sample)
        let now = ProcessInfo.processInfo.systemUptime
        if now - last > 0.24 && !batch.isEmpty {
            rows = Array((rows + batch).suffix(1200))
            batch.removeAll(keepingCapacity: true)
            last = now
        }
    }
    func clear() {
        rows = []
        batch = []
    }
}

@MainActor
final class Workbench: ObservableObject {
    @Published var profile = Profile.initial()
    @Published var inputs = Inputs()
    @Published var page = 0
    @Published var signalPage = SignalPage.modules
    @Published var gt350 = false
    @Published var speed = 1.0
    @Published var selection = false
    @Published var fordFiles = false
    @Published var diagnostics: DiagnosticSnapshot?
    @Published var monitor = false
    @Published var processorPanel = false {
        didSet {
            if connected && oldValue != processorPanel {
                pending.append(processorPanel ? "devices on" : "devices off")
            }
        }
    }
    @Published var onBootStop: String?
    @Published var onBootHistory = false
    @Published var fault: String?
    @Published var paused = false {
        didSet {
            if paused && !oldValue && connected {
                // Snapshot throttling can leave the final packet off
                // screen. The next poll requests it without consuming
                // a guest step, so the frozen view is the real boundary.
                pending.append("lcd")
                poll()
            }
        }
    }
    @Published var reading = Reading()
    @Published var waitingForFiles = false
    @Published var connected = false
    @Published var actual = 0.0
    @Published var key = ""
    let log = MonitorLog()
    private let serial = VirtualSerial()
    private var chipCopy: ChipCopy?
    @Published private(set) var recorder: VirtualCapture?
    private var captureNeedsHeader = false
    @Published private(set) var savedRecording: (url: URL, rows: Int)?
    var recordingLabel: String {
        guard let recorder else { return "Record virtual CAN   ⌘L" }
        return "Stop recording " + recorder.url.lastPathComponent + "   ⌘L"
    }
    private var serialEpoch = 0
    // Pins 3 and 11 on this virtual harness are independent of the
    // raw-frame sender's selected wire. A disconnected port can be rewired.
    @Published var pins311 = 1
    @Published var serialPath = ""
    @Published var serialDetail = ""
    @Published var attached = false
    func togglePort() {
        if serial.isOpen {
            serial.close()
            return
        }
        guard connected else { return }
        serial.emit = { [weak self] event in
            guard let self else { return }
            switch event {
            case let .state(path, attached, epoch, detail):
                self.serialPath = path
                self.serialEpoch = epoch
                self.attached = attached
                self.serialDetail = detail
                self.pending.removeAll { $0.hasPrefix("ft ") }
                self.pending.append(!path.isEmpty && attached ? "ft open \(self.pins311)" : "ft close")
            case let .bytes(bytes, epoch):
                guard epoch == self.serialEpoch else { return }
                let digits = Array("0123456789ABCDEF".utf8)
                var line = [UInt8]()
                line.reserveCapacity(2 * bytes.count)
                for b in bytes {
                    line.append(digits[Int(b >> 4)])
                    line.append(digits[Int(b & 15)])
                }
                self.pending.append("ft " + String(decoding: line, as: UTF8.self))
                self.poll()
            }
        }
        serial.open()
    }
    private var checkpoint: Inputs?
    private var worker = DispatchQueue(label: "ipc.session", qos: .userInitiated)
    private var session: Session?
    private var timer: Timer?
    private var pending = [String]()
    private var stepping: Int?
    private var busy = false
    /// Pausing may leave the last timed exchange in flight. Only at
    /// this boundary have the writer and published snapshot both
    /// processed it and the zero-time refresh that follows it.
    var atPauseBoundary: Bool {
        connected && paused && !busy && pending.isEmpty && stepping == nil && !captureNeedsHeader
    }
    private var generation = 0
    private var lastDraw = 0.0
    private var requestTime = 0.0
    private var remainder = 0.0
    private var measureStart = 0.0
    private var measureMS = 0.0
    private var pendingHold: DispatchWorkItem?
    private var keyHeld = false
    var hardwareGap: Bool { reading["stops"] > 0 || reading["invalidPWM"] > 0 || reading.error != nil }
    var canDrive: Bool {
        connected && profile.boot != .pattern && !profile.replayOnly && inputs.power != .off && reading.error == nil
    }
    var coverage: String { profile.boot == .pattern ? "Strict" : profile.coverage.rawValue }

    func beginClock() {
        let timer = Timer(timeInterval: 1 / 60, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.poll() }
        }
        RunLoop.main.add(timer, forMode: .common)
        self.timer = timer
    }
    func load(_ profile: Profile) {
        disconnect()
        self.profile = profile
        if let encoded = try? JSONEncoder().encode(profile) {
            UserDefaults.standard.set(encoded, forKey: "lastProfile")
        }
        selection = false
    }
    func disconnect() {
        stopRecording()
        if serial.isOpen { serial.close() }
        let old = session
        old?.cancel()
        session = nil
        waitingForFiles = false
        generation += 1
        busy = false
        connected = false
        checkpoint = nil
        chipCopy = nil
        reading = Reading()
        inputs.power = .off
        paused = false
        stepping = nil
        pendingHold?.cancel()
        key = ""
        keyHeld = false
        pending.removeAll()
        log.clear()
        actual = 0
        measureStart = 0
        requestTime = 0
        remainder = 0
        worker.async { old?.close() }
        worker = DispatchQueue(label: "ipc.session", qos: .userInitiated)
    }
    func power() {
        if !profile.complete {
            selection = true
            return
        }
        if !connected {
            do {
                let url = Bundle.main.executableURL!.deletingLastPathComponent().appendingPathComponent(
                    "full_emulator")
                session = try Session(profile: profile, executable: url)
                connected = true
                let sessionNumber = generation
                DispatchQueue.main.asyncAfter(deadline: .now() + 3) { [weak self] in
                    guard let self, self.generation == sessionNumber, self.reading.fields.isEmpty else {
                        return
                    }
                    self.waitingForFiles = true
                }
                inputs.power = .on
                if let target = onBootStop {
                    pending.append("break \(target)")
                    onBootStop = nil
                }
                if onBootHistory { pending.append("history 48") }
                if processorPanel { pending.append("devices on") }
                if profile.replayOnly {
                    pending.append(inputs.command("selector"))
                } else if profile.boot != .pattern { pending += inputs.initial }
                paused = false
                requestTime = 0
                poll()
            } catch { fault = error.localizedDescription }
            return
        }
        if profile.boot == .pattern || profile.replayOnly {
            disconnect()
            return
        }
        inputs.power = inputs.power.next
        if inputs.power == .off && inputs.values["turn"] != 3 { set("turn", 0) }
        pending += ["set ignition \(inputs.power == .off ? 0 : 1)", inputs.command("rpm")]
        // Key-off is a vehicle signal. Keep the board running to let the
        // firmware shut down, write EEPROM and decide what remains lit.
        paused = false
    }
    func selectPanelMode(_ mode: PanelMode) {
        inputs.panelMode = mode
        if connected && profile.boot != .pattern && !profile.replayOnly {
            pending.append(mode.command)
        }
    }
    func set(_ name: String, _ value: Int) {
        inputs.values[name] = value
        if connected && profile.boot != .pattern { pending.append(inputs.command(name)) }
    }
    func startRamp() {
        guard canDrive, inputs.power == .running else { return }
        pending.append(inputs.drive.command)
    }
    func holdSpeed() {
        if canDrive { pending.append("ramp stop") }
    }
    // A ramp lives in Rust, including its clock and checkpoint.
    // Keep the ordinary sliders aligned with the most recent sample
    // without turning a rendered value back into a vehicle command.
    private func displayRamp(_ frame: Reading, commands: [String]) {
        guard frame.fields["road"] != nil, inputs.power != .off,
            frame["rampLeft"] > 0 || reading["rampLeft"] > 0
                || commands.contains(where: { $0.hasPrefix("ramp ") || $0 == "restore" })
        else { return }
        guard !pending.contains("restore") else { return }
        let mph = DriveSettings.mph(frame["road"])
        if inputs.values["speed"] != mph && !pending.contains(where: { $0.hasPrefix("set speed ") }) {
            inputs.values["speed"] = mph
        }
        if inputs.power == .running && inputs.values["rpm"] != frame["rpm"]
            && !pending.contains(where: { $0.hasPrefix("set rpm ") }) {
            inputs.values["rpm"] = frame["rpm"]
        }
    }
    func updateSensors(_ change: (inout SensorInputs) -> Void) {
        let before = inputs.sensors.commands
        change(&inputs.sensors)
        guard connected, profile.boot != .pattern, !profile.replayOnly else { return }
        for (previous, current) in zip(before, inputs.sensors.commands) where previous != current {
            pending.append(current)
        }
    }
    func tap(_ k: String) {
        guard canDrive else { return }
        pending.append("tap " + k)
    }
    func keyDown(_ k: String) {
        guard canDrive && key.isEmpty else { return }
        key = k
        tap(k)
        // A quick click receives a full virtual tap. Keep a sustained
        // physical press down once the initial tap has been sampled.
        let job = DispatchWorkItem { [weak self] in
            guard let self, self.key == k else { return }
            self.keyHeld = true
            self.pending.append("hold " + k)
        }
        pendingHold = job
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.12, execute: job)
    }
    func keyUp() {
        pendingHold?.cancel()
        pendingHold = nil
        if keyHeld { pending.append("release") }
        keyHeld = false
        key = ""
    }
    func reset() {
        if !connected {
            power()
            return
        }
        pending.append("reset")
        paused = false
        requestTime = 0
    }
    func step() {
        guard paused && connected && reading["standby"] == 0 else { return }
        stepping = 1
    }
    func mark() {
        guard connected else { return }
        checkpoint = inputs
        pending.append("save")
    }
    func restore() {
        guard let saved = checkpoint else { return }
        // A replayable file must contain just one forward timeline.
        stopRecording()
        keyUp()
        if serial.isOpen { serial.close("Reopen the adapter after restoring a checkpoint.") }
        inputs = saved
        log.clear()
        pending.append("restore")
        pending.append("release")
        requestTime = 0
        measureStart = 0
        paused = true
    }
    func arm(_ target: String?) {
        if connected { pending.append("break " + (target ?? "off")) }
        else { onBootStop = target }
    }
    func setHistory(_ enabled: Bool) {
        onBootHistory = enabled
        if connected { pending.append(enabled ? "history 48" : "history 0") }
    }
    func acknowledge(bus: Int, enabled: Bool) {
        if connected { pending.append("ack \(bus) \(enabled ? 1 : 0)") }
    }
    func transmitFault(bus: Int, enabled: Bool) {
        if connected { pending.append("tx-fault \(bus) \(enabled ? 1 : 0)") }
    }
    func send(bus: Int, format: String, id: String, data: String) {
        if connected { pending.append("send \(bus) \(format) \(id) \(data)") }
    }
    func toggleRecording() {
        if recorder != nil {
            stopRecording()
            return
        }
        guard let url = VirtualCapture.choose() else { return }
        do { try record(to: url) }
        catch { fault = error.localizedDescription }
    }
    func record(to url: URL) throws {
        guard recorder == nil, !profile.containsInput(url) else {
            throw LinkError.issue("Choose a new file for this recording.")
        }
        recorder = try VirtualCapture(destination: url)
        savedRecording = nil
        captureNeedsHeader = true
        if connected {
            // Request a header even when the CPU is paused.
            poll()
        }
    }
    func stopRecording() {
        guard let file = recorder else { return }
        recorder = nil
        captureNeedsHeader = false
        // A batch already handed to the worker finishes before this
        // close. New batches cannot acquire the old destination.
        worker.async {
            do {
                let count = try file.finish()
                DispatchQueue.main.async { [weak self] in
                    if self?.recorder == nil { self?.savedRecording = (file.url, count) }
                }
            } catch {
                let reason = error.localizedDescription
                DispatchQueue.main.async { [weak self] in
                    self?.fault = "Could not finish the CAN recording. " + reason
                }
            }
        }
    }
    func saveChip(_ format: ChipEncoding) {
        guard connected, chipCopy == nil else {
            NSSound.beep()
            return
        }
        let token = generation
        guard let request = ChipCopy.choose(format, tick: reading["tick"]),
              connected, token == generation else { return }
        chipCopy = request
        pending.append(format.command)
        poll()
    }
    func exportLCD() {
        guard let image = reading.image else { return }
        let panel = NSSavePanel()
        panel.allowedContentTypes = [.png]
        panel.nameFieldStringValue = "IPC-LCD-\(reading["scans"]).png"
        guard panel.runModal() == .OK, let url = panel.url else { return }
        guard !profile.containsInput(url) else {
            fault = "Choose a new file for the LCD image."
            return
        }
        do {
            let rep = NSBitmapImageRep(cgImage: image)
            guard let png = rep.representation(using: .png, properties: [:]) else {
                throw LinkError.issue("PNG encoder returned no data.")
            }
            try png.write(to: url, options: .atomic)
        } catch { fault = error.localizedDescription }
    }
    private func poll() {
        guard let pipe = session, !busy else { return }
        let now = ProcessInfo.processInfo.systemUptime
        if paused && pending.isEmpty && stepping == nil && !captureNeedsHeader {
            requestTime = now
            measureStart = 0
            return
        }
        // [MODEL HOST-03] Long window stalls do not generate unlimited
        // catch-up work. Pace on host elapsed time in slices up to 125 ms.
        let elapsed = requestTime == 0 ? 0.016 : min(0.125, now - requestTime)
        requestTime = now
        let due = paused ? 0 : (speed == 0 ? 60 : 1000 * elapsed * speed + remainder)
        let n = Int(due)
        remainder = due - Double(n)
        var commands = pending
        pending.removeAll(keepingCapacity: true)
        let file = recorder
        if file != nil {
            commands.append("csv")
            captureNeedsHeader = false
        }
        if let count = stepping {
            commands.append("step \(count)")
            stepping = nil
        } else {
            commands.append("run \(n)")
        }
        let client = serialEpoch
        let token = generation
        let batch = commands
        busy = true
        worker.async { [weak self] in
            let response = Result {
                var result = try pipe.exchange(batch)
                if let file {
                    do { result.capturedRows = try file.append(result) }
                    catch { result.recordingError = error.localizedDescription }
                    result.csv = nil
                }
                return result
            }
            DispatchQueue.main.async {
                guard let self, self.generation == token else { return }
                self.busy = false
                switch response {
                case .success(let frame):
                    if let error = frame.recordingError {
                        if self.recorder === file { self.stopRecording() }
                        self.fault = "CAN recording stopped. " + error
                    }
                    if self.waitingForFiles { self.waitingForFiles = false }
                    if frame.chip != nil, let copy = self.chipCopy {
                        self.chipCopy = nil
                        do {
                            try copy.save(frame)
                            let flash = copy.format == .dataFlash
                            if flash ? frame.fields["dflashPhase"] != "Idle" : frame["chipDue"] != 0 {
                                let note = NSAlert()
                                note.messageText = flash ? "Saved committed data flash" : "Saved committed EEPROM words"
                                note.informativeText = "An internal write or erase was still in progress. Its result is absent from this copy."
                                note.runModal()
                            }
                        } catch {
                            self.fault = error.localizedDescription
                        }
                    }
                    // [UNIMPLEMENTED FT-09] One delivery per host slice.
                    // Physical FT buffering, USB pacing and loss are unmeasured.
                    self.serial.enqueue(frame.serial, session: client)
                    self.log.append(frame.traffic)
                    let time = ProcessInfo.processInfo.systemUptime
                    // The inspector consumes snapshots at 8 Hz. The serial
                    // byte stream and virtual wire still run at every slice.
                    let stopped = frame.fields["stopped"] != nil
                    if (!self.monitor && !self.processorPanel) || time - self.lastDraw >= 0.125
                        || self.paused || frame.error != nil || stopped
                        || frame["saved"] != self.reading["saved"]
                        || frame.fields["armed"] != self.reading.fields["armed"]
                    {
                        self.displayRamp(frame, commands: batch)
                        self.reading = frame
                        self.lastDraw = time
                    }
                    if frame.error != nil || stopped { self.paused = true }
                    if time - self.measureStart >= 0.5 {
                        if self.measureStart > 0 {
                            self.actual = max(
                                0, (frame.ms - self.measureMS) / (1000 * (time - self.measureStart)))
                        }
                        self.measureMS = frame.ms
                        self.measureStart = time
                    }
                    if !self.pending.isEmpty || (self.speed == 0 && !self.paused) { self.poll() }
                case .failure(let error):
                    self.disconnect()
                    self.fault = error.localizedDescription
                }
            }
        }
    }
}
