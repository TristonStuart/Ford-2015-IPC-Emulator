import Darwin
import Foundation

// Open only the temporary PTY created by this very test.
@MainActor
func serialCheck(_ model: Workbench) async throws {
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
    print("PASS PTY, local discovery and serial adapter setup")
}
