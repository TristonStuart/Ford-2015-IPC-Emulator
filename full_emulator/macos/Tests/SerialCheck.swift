import Darwin
import Foundation

// Open only the temporary PTY created by this very test.
@MainActor
func serialCheck(_ model: Workbench, inspect: () async throws -> Void) async throws {
    model.togglePort()
    defer { if !model.serialPath.isEmpty { model.togglePort() } }
    guard let port = FR33VirtualPort.active(), port.pid == getpid(), port.path == model.serialPath else {
        throw LinkError.issue("Virtual adapter discovery failed. " + model.serialDetail)
    }
    let client = Darwin.open(port.path, O_RDWR | O_NOCTTY | O_NONBLOCK)
    guard client >= 0 else { throw LinkError.issue("Could not open test PTY") }
    defer { Darwin.close(client) }
    var raw = termios()
    guard tcgetattr(client, &raw) == 0 else { throw LinkError.issue("Cannot inspect test PTY") }
    cfmakeraw(&raw)
    raw.c_cflag |= tcflag_t(CLOCAL | CREAD | CS8)
    guard cfsetspeed(&raw, 115200) == 0, tcsetattr(client, TCSANOW, &raw) == 0 else {
        throw LinkError.issue("Cannot set test link to raw mode")
    }
    func query(_ command: String) async throws -> String {
        let bytes = Array((command + "\r").utf8)
        let n = bytes.withUnsafeBytes { Darwin.write(client, $0.baseAddress!, bytes.count) }
        guard n == bytes.count else { throw LinkError.issue("Incomplete test write") }
        var reply = [UInt8]()
        for _ in 0..<90 {
            try await Task.sleep(nanoseconds: 20_000_000)
            var output = [UInt8](repeating: 0, count: 512)
            let size = Darwin.read(client, &output, 512)
            if size > 0 { reply.append(contentsOf: output.prefix(size)) }
            if reply.last == 62 { return String(decoding: reply, as: UTF8.self) }
        }
        throw LinkError.issue("The PTY did not reply. " + model.serialDetail)
    }
    let id = try await query("DXI")
    guard id.contains("Virtual") else { throw LinkError.issue("Unexpected adapter identity") }
    for command in ["ATE0", "ATSH720", "ATCRA728"] {
        guard try await query(command).contains("OK") else { throw LinkError.issue("Adapter setup failed") }
    }
    let reply = try await query("3E00")
    if model.profile.boot == .pattern {
        guard reply.contains("NO DATA") else {
            throw LinkError.issue("Synthetic LCD must not fabricate ECU data")
        }
    } else {
        guard reply.contains("7E 00") else { throw LinkError.issue("Guest did not answer tester present") }
    }
    // Exercise the second connector pair using the Mac client's DVI
    // settings. Only a reply from the virtual IPC can satisfy this check.
    guard try await query("DXDP1").contains("OK") else {
        throw LinkError.issue("Could not enter binary mode.")
    }
    func packet(_ cmd: UInt8, _ data: [UInt8]) -> [UInt8] {
        var result = [cmd, UInt8(data.count)] + data
        let sum = result.reduce(UInt8(0)) { $0 &+ $1 }
        result.append(~sum)
        return result
    }
    func transfer(_ bytes: [UInt8], expecting expected: [UInt8]) async throws {
        let n = bytes.withUnsafeBytes { Darwin.write(client, $0.baseAddress!, bytes.count) }
        guard n == bytes.count else { throw LinkError.issue("Incomplete DVI test write") }
        var received = [UInt8]()
        for _ in 0..<90 {
            try await Task.sleep(nanoseconds: 20_000_000)
            var output = [UInt8](repeating: 0, count: 512)
            let n = Darwin.read(client, &output, 512)
            if n > 0 { received.append(contentsOf: output.prefix(n)) }
            if received.count >= expected.count { break }
        }
        guard received == expected else {
            throw LinkError.issue("Unexpected response on the 3/11 virtual serial path.")
        }
    }
    let filter: [UInt8] = [0, 0, 0, 1, 1, 0, 0, 7, 0x28, 0, 0, 7, 0xFF, 0, 0, 7, 0x20]
    let setup: [(UInt8, [UInt8])] = [
        (0x31, [2, 0]), (0x31, [1, 4]), (0x34, [0x15, 6]), (0x34, filter), (0x31, [2, 1]),
    ]
    try await transfer(
        setup.flatMap { packet($0.0, $0.1) },
        expecting: setup.flatMap { packet($0.0 + 0x10, $0.1) })
    let response = model.profile.boot == .pattern ? [] : packet(8, [0, 0, 7, 0x28, 0x7e, 0])
    try await transfer(packet(0x10, [0, 0, 7, 0x20, 0x3e, 0]), expecting: packet(0x20, [0]) + response)
    for _ in 0..<40 {
        if model.reading.fields["ftPins"] == "3/11" { break }
        try await Task.sleep(nanoseconds: 20_000_000)
    }
    guard model.reading.fields["ftPins"] == "3/11", model.reading["ftBus"] == 1,
        model.reading["ftHz"] == 500000, model.reading["ftMiss"] == 0
    else {
        throw LinkError.issue("Pins 3/11 were not on the 500 kbit/s CAN1 wire.")
    }
    print("PASS DVI protocol 4, preset 6, pins 3/11 on CAN1")
    try await inspect()
    print("PASS PTY, local discovery and serial adapter setup")
}
