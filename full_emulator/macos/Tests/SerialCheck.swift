import Darwin
import Foundation

// Open only the temporary PTY created by this very test.
@MainActor
func serialCheck(_ model: Workbench, inspect: () async throws -> Void) async throws -> [UInt8] {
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
    func exchange(_ bytes: [UInt8], count: Int) async throws -> [UInt8] {
        let n = bytes.withUnsafeBytes { Darwin.write(client, $0.baseAddress!, bytes.count) }
        guard n == bytes.count else { throw LinkError.issue("Incomplete DVI test write") }
        var received = [UInt8]()
        for _ in 0..<90 {
            try await Task.sleep(nanoseconds: 20_000_000)
            var output = [UInt8](repeating: 0, count: 512)
            let n = Darwin.read(client, &output, 512)
            if n > 0 { received.append(contentsOf: output.prefix(n)) }
            if received.count >= count { break }
        }
        guard received.count == count else { throw LinkError.issue("Unexpected DVI serial length.") }
        return received
    }
    func transfer(_ bytes: [UInt8], expecting expected: [UInt8]) async throws {
        guard try await exchange(bytes, count: expected.count) == expected else {
            throw LinkError.issue("Unexpected response on the 3/11 virtual serial path.")
        }
    }
    let filter: [UInt8] = [0, 0, 0, 1, 1, 0, 0, 7, 0x28, 0, 0, 7, 0xFF, 0, 0, 7, 0x20]
    let setup: [(UInt8, [UInt8])] = [
        (0x31, [2, 0]), (0x31, [1, 4]), (0x34, [0x15, 6]),
        (0x34, [0x0B, 1]), (0x34, [0x0F, 1]), (0x34, [0x0D, 0]), (0x34, [0x0E, 1]),
        (0x34, [0x18, 0]), (0x34, [0x19, 0]), (0x34, filter), (0x31, [2, 1]),
    ]
    try await transfer(
        setup.flatMap { packet($0.0, $0.1) },
        expecting: setup.flatMap { packet($0.0 + 0x10, $0.1) })
    let response = model.profile.boot == .pattern ? [] : packet(8, [0, 0, 7, 0x28, 2, 0x7e, 0, 0, 0, 0, 0, 0])
    try await transfer(packet(0x10, [0, 0, 7, 0x20, 0x3e, 0]), expecting: packet(0x20, [0]) + response)
    // AJ reference only. Check the identification envelope and compare the
    // variable data with this run's CAN recording, never a stored part number.
    var assembled = [UInt8]()
    if model.profile.boot != .pattern {
        let ack = packet(0x20, [0])
        let request = packet(0x10, [0, 0, 7, 0x20, 0x22, 0xF1, 0x13])
        let record = try await exchange(request, count: ack.count + 2 + 33 + 1)
        let network = record.dropFirst(ack.count)
        guard record.starts(with: ack), network.starts(with: [8, 33, 0, 0, 7, 0x28]),
            network.reduce(UInt8(0), &+) == 0xFF
        else { throw LinkError.issue("Invalid DVI network header or checksum.") }
        assembled = Array(network.dropFirst(6).dropLast())
        guard assembled.starts(with: [0x10, 27, 0x62, 0xF1, 0x13]) else {
            throw LinkError.issue("Missing ISO-TP first frame in the DVI identification reply.")
        }
    }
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
    try await transfer(packet(0x25, []), expecting: packet(0x35, []))
    guard try await query("ATZ ").contains("ELM327") else {
        throw LinkError.issue("Adapter did not return to text mode after reboot.")
    }
    print("PASS PTY, local discovery, DVI reboot and text mode")
    return assembled
}

// Match all bytes, in wire order, including the adapter's flow-control frame.
// The 27-byte AJ identification payload fills one FF and exactly three CFs.
func checkSerialRecording(_ lines: [Substring], assembled: [UInt8]) throws {
    let pairs = lines.filter { $0.contains(",adapter,") || $0.contains(",ipc,") && $0.contains(",0x728,") }
    let tester = [("adapter", "023E000000000000"), ("ipc", "027E000000000000")]
    func hex(_ bytes: ArraySlice<UInt8>) -> String {
        bytes.map { String(format: "%02X", $0) }.joined()
    }
    let expected = tester + tester + [
        ("adapter", "0322F11300000000"), ("ipc", hex(assembled.prefix(8))),
        ("adapter", "3000000000000000"), ("ipc", "21" + hex(assembled[8..<15])),
        ("ipc", "22" + hex(assembled[15..<22])), ("ipc", "23" + hex(assembled[22..<29])),
    ]
    guard pairs.count == expected.count else { throw LinkError.issue("Missing a serial transaction") }
    for (row, (sender, data)) in zip(pairs, expected) {
        let fields = row.split(separator: ",", omittingEmptySubsequences: false)
        let request = sender == "adapter"
        guard fields.count == 13, fields[2] == "1", fields[3] == sender,
            fields[4] == "500000", fields[5] == "500000", fields[6] == (request ? "0x720" : "0x728"),
            fields[10] == data, fields[12] == (request ? "Received" : "Sent")
        else { throw LinkError.issue("CAN1 recording differs from the PTY transaction.") }
    }
    print("PASS ELM and DVI, retained PCI, flow control and all 10 CAN1 frames")
}
