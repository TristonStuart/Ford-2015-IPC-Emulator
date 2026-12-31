import CoreGraphics
// Host framing only. The Rust process owns clocks, firmware and all devices.
import Foundation

struct Profile: Codable, Equatable {
    enum Boot: String, Codable, CaseIterable {
        case reset = "PBL reset"
        case application = "Application only"
        case pattern = "LCD self-test"
    }
    enum Memory: String, Codable, CaseIterable {
        case logical = "Logical dump"
        case physical = "Physical dump"
        case asBuilt = "FORScan As-Built"
        case gtExample = "GT example"
        var flag: String {
            switch self {
            case .logical: return "--eeprom-logical"
            case .physical: return "--eeprom-physical"
            case .asBuilt: return "--as-built"
            case .gtExample: return "--eeprom-example"
            }
        }
    }
    var pbl = ""
    var exe = ""
    var graphics = ""
    var eeprom = ""
    var flash = ""
    var bootROM: String?
    var romPath: String {
        get { bootROM ?? "" }
        set { bootROM = newValue.isEmpty ? nil : newValue }
    }
    var naming = ""
    var boot = Boot.reset
    var memory = Memory.logical

    // Persist a portable choice in the profile, never an app bundle path.
    mutating func useGTExample() {
        memory = .gtExample
        eeprom = ""
        naming = ""
    }
    mutating func setEEPROMFile(_ path: String) {
        if ["ab", "abt"].contains(URL(fileURLWithPath: path).pathExtension.lowercased()) {
            memory = .asBuilt
        } else if path.isEmpty || memory == .asBuilt || memory == .gtExample {
            memory = .logical
        }
        eeprom = path
        naming = ""
    }
    var fallback = false
    var assumeSlots: Bool?
    var i2cFixtures: Bool?
    var ledDrivers: Bool?
    enum I2CMode: String, CaseIterable {
        case open = "Open"
        case leds = "LED drivers"
        case fixtures = "Test pair"
    }
    var i2cMode: I2CMode {
        get {
            // [ASSUMPTION LED-06] Default the Mac to the LED pair only
            // when a saved profile never selected an I²C configuration.
            if boot == .pattern { return .open }
            if ledDrivers == true { return .leds }
            if i2cFixtures == true { return .fixtures }
            return ledDrivers == nil && i2cFixtures == nil ? .leds : .open
        }
        set {
            ledDrivers = newValue == .leds
            i2cFixtures = newValue == .fixtures
        }
    }
    var litPanel: Bool { boot != .pattern && i2cMode == .leds }
    var timing: Timing?
    var pir: String?
    var pvr: String?
    var svr: String?
    var eepromCycle: Int?
    var canLog: String?
    var routeCAN: Int?
    var mixCAN: Bool?
    enum Coverage: String, CaseIterable {
        case strict = "Strict"
        case slots = "Unused slots"
        case compatible = "Compatibility"
    }
    var coverage: Coverage {
        get { assumeSlots == true ? .slots : fallback ? .compatible : .strict }
        set {
            assumeSlots = newValue == .slots
            fallback = newValue == .compatible
        }
    }
    var crystal = 4_000_000
    var pll = 200
    var rate0 = 500_000
    var rate1 = 500_000
    var label: String {
        if boot == .pattern { return boot.rawValue }
        if !naming.isEmpty { return naming }
        let name = !exe.isEmpty ? exe : pbl
        return name.isEmpty ? "Select firmware" : URL(fileURLWithPath: name).lastPathComponent
    }
    var complete: Bool {
        guard timingIssue == nil else { return false }
        switch boot {
        case .reset: return !pbl.isEmpty
        case .application: return !exe.isEmpty
        case .pattern: return true
        }
    }
    // [OBSERVER EVT-01] Bounded transitions only. Instruction history
    // is a separate, opt-in observer.
    var arguments: [String] { ["--session", "--events", "64", "--boot-status"] + setupArguments }
    var setupArguments: [String] {
        var result = [String]()
        guard boot != .pattern else { return result }
        if boot == .application { result += ["--application-only"] } else { result += ["--pbl", pbl] }
        switch coverage {
        case .strict: break
        case .compatible: result += ["--compat"]
        case .slots: result += ["--assume-unused-writes"]
        }
        switch i2cMode {
        case .leds: result.append("--led-pair")
        case .fixtures: result += ["--i2c-device", "1:60", "--i2c-device", "1:61"]
        case .open: break
        }
        for (flag, path) in [
            ("--exe", exe), ("--data", graphics), (memory.flag, memory == .gtExample ? "gt" : eeprom),
            ("--dflash", flash), ("--boot-rom", romPath),
        ] where !path.isEmpty {
            result += [flag, path]
        }
        for (flag, field) in [("--pir", pir), ("--pvr", pvr), ("--svr", svr)] {
            if let field, let digits = Self.idDigits(field), !digits.isEmpty {
                result += [flag, digits]
            }
        }
        return result + playbackArguments + [
            "--timing", timingMode.rawValue, "--eeprom-cycle-us", String(writeMicros),
            "--crystal-hz", String(crystal), "--pll-lock-us", String(pll),
            "--can0-rate", String(rate0), "--can1-rate", String(rate1),
        ]
    }
    static func initial() -> Profile {
        #if BENCH_TEST
        // The packaging harness must never load the desktop user's profile.
        return Profile()
        #else
        if let bytes = UserDefaults.standard.data(forKey: "lastProfile"),
            let last = try? JSONDecoder().decode(Profile.self, from: bytes)
        {
            return last
        }
        // A local development copy can carry an explicitly selected manifest.
        // The public app and the source archive ship without this file.
        if let url = Bundle.main.url(forResource: "LocalProfile", withExtension: "json"),
            let bytes = try? Data(contentsOf: url),
            let local = try? JSONDecoder().decode(Profile.self, from: bytes)
        {
            return local
        }
        return Profile()
        #endif
    }
}

struct Reading {
    var fields = [String: String]()
    var error: String?
    var image: CGImage?
    var traffic: [String] = []
    var serial = Data()
    var chip: Data?
    var csv: Data?
    var recordingError: String?
    var capturedRows = 0
    subscript(_ name: String) -> Int { Int(fields[name] ?? "") ?? 0 }
    var ms: Double { Double(self["tick"]) / 64000 }
    func hex(_ name: String) -> String { String(format: "%08X", self[name]) }
}

enum LinkError: LocalizedError {
    case issue(String)
    var errorDescription: String? {
        switch self {
        case .issue(let message): return message
        }
    }
}

// All synchronous reads and writes run on one worker queue. The next
// request is sent only after the previous response has been consumed.
final class Session: @unchecked Sendable {
    private let process = Process()
    private let source = Pipe()
    private let sink = Pipe()
    private let errors = Pipe()
    private var last: CGImage?
    private(set) var stopped = false
    init(profile: Profile, executable: URL) throws {
        guard profile.complete else { throw LinkError.issue("Select the required boot image.") }
        process.executableURL = executable
        process.arguments = profile.arguments
        process.standardInput = source
        process.standardOutput = sink
        process.standardError = errors
        try process.run()
        do {
            try source.fileHandleForWriting.write(contentsOf: Data("mycolor on\n".utf8))
        } catch {
            close()
            throw error
        }
    }
    // Process termination is independent of the worker, so a file-open
    // prompt cannot block ending a session or opening another profile.
    func cancel() {
        if process.isRunning { process.terminate() }
    }
    func close() {
        if stopped { return }
        stopped = true
        try? source.fileHandleForWriting.close()
        if process.isRunning { process.terminate() }
        try? sink.fileHandleForReading.close()
        try? errors.fileHandleForReading.close()
    }
    deinit { close() }
    private func readBytes(_ count: Int) throws -> Data {
        var out = Data()
        out.reserveCapacity(count)
        while out.count < count {
            guard let next = try sink.fileHandleForReading.read(upToCount: count - out.count), !next.isEmpty
            else {
                let message = String(
                    decoding: errors.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
                throw LinkError.issue(message.isEmpty ? "The emulator process exited." : message)
            }
            out.append(next)
        }
        return out
    }
    func exchange(_ commands: [String]) throws -> Reading {
        let command = commands.joined(separator: "\n") + "\n"
        try source.fileHandleForWriting.write(contentsOf: Data(command.utf8))
        let count = try readBytes(4).reduce(0) { $0 * 256 + Int($1) }
        let metadata = String(decoding: try readBytes(count), as: UTF8.self)
        let lines = metadata.split(separator: "\n")
        guard let info = lines.first, info.hasPrefix("IPC1 ") else {
            throw LinkError.issue("Unexpected session response.")
        }
        var result = Reading()
        for item in info.split(separator: " ").dropFirst() {
            let kv = item.split(separator: "=", maxSplits: 1)
            if kv.count == 2 { result.fields[String(kv[0])] = String(kv[1]) }
        }
        for line in lines.dropFirst() {
            if line.hasPrefix("!") {
                result.error = String(line.dropFirst())
            } else if line.hasPrefix(":") {
                let bytes = Array(line.dropFirst().utf8)
                guard bytes.count % 2 == 0 else { throw LinkError.issue("Malformed serial data") }
                func digit(_ b: UInt8) throws -> UInt8 {
                    if (48...57).contains(b) { return b - 48 }
                    if (65...70).contains(b) { return b - 55 }
                    throw LinkError.issue("Invalid serial nibble")
                }
                for i in stride(from: 0, to: bytes.count, by: 2) {
                    result.serial.append(try digit(bytes[i]) << 4 | digit(bytes[i + 1]))
                }
            } else {
                result.traffic.append(String(line))
            }
        }
        let width = result["width"]
        let height = result["height"]
        let size = result["pixels"]
        if width == 0 || height == 0 { last = nil }
        if size > 0 {
            guard width > 0, height > 0, width <= 4080, height <= 1023, size == width * height * 4 else {
                throw LinkError.issue("Invalid LCD buffer dimensions.")
            }
            let bytes = try readBytes(size)
            guard let data = CGDataProvider(data: bytes as CFData),
                let frame = CGImage(
                    width: width, height: height, bitsPerComponent: 8, bitsPerPixel: 32,
                    bytesPerRow: width * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!,
                    bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.noneSkipLast.rawValue),
                    provider: data, decode: nil, shouldInterpolate: false, intent: .defaultIntent)
            else {
                throw LinkError.issue("Could not display this framebuffer.")
            }
            last = frame
        }
        if result.fields["chipBytes"] != nil {
            guard let kind = ChipEncoding(rawValue: result.fields["chipFormat"] ?? ""),
                result["chipBytes"] == kind.byteCount else {
                throw LinkError.issue("Invalid virtual memory reply.")
            }
            result.chip = try readBytes(kind.byteCount)
        }
        if result.fields["csvBytes"] != nil {
            guard result["csvBytes"] > 0 else { throw LinkError.issue("Invalid CAN report length.") }
            result.csv = try readBytes(result["csvBytes"])
        }
        result.image = last
        return result
    }
}
