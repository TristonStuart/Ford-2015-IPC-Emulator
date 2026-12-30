import Darwin
// Optional discovery for native, unsandboxed Mac serial clients. The label
// is presentation only. Always open the associated real PTY path.
//
// After filtering physical ports, append this separate choice on refresh:
//   if let ft = FR33VirtualPort.active() {
//       // Display ft.name and retain ft as the selection.
//   }
// Just before connecting, check ft.isCurrent and pass ft.path to the
// serial transport at 115200 baud, 8N1, raw mode and no flow control.
// If the port closed or changed, refresh and let the user choose again.
// Discovery never opens or probes any device.
import Foundation

public struct FR33VirtualPort: Codable, Hashable, Sendable {
    public let path: String
    public let pid: Int32
    public let device: Int32
    public let instance: String
    public var name: String { "OBDX Pro FT — FR33 Virtual (serial)" }
    public var isCurrent: Bool { Self.active() == self }
    static var record: URL {
        #if BENCH_TEST
            // Keep the harness private to its process. A running user's
            // published PTY and any attached serial client stay untouched.
            let name = "local.fr33.obdx-ft.test.\(getpid()).json"
        #else
            let name = "local.fr33.obdx-ft.json"
        #endif
        return FileManager.default.temporaryDirectory.appendingPathComponent(name)
    }
    public static func active() -> FR33VirtualPort? {
        var recordInfo = stat()
        guard lstat(record.path, &recordInfo) == 0, recordInfo.st_uid == getuid(),
            (recordInfo.st_mode & S_IFMT) == S_IFREG, recordInfo.st_size > 0, recordInfo.st_size < 1024,
            let data = try? Data(contentsOf: record),
            let port = try? JSONDecoder().decode(Self.self, from: data),
            port.pid > 1, kill(port.pid, 0) == 0,
            port.path.range(of: #"^/dev/ttys[0-9]+$"#, options: .regularExpression) != nil
        else { return nil }
        var info = stat()
        guard lstat(port.path, &info) == 0, (info.st_mode & S_IFMT) == S_IFCHR,
            info.st_uid == getuid(), info.st_rdev == port.device
        else { return nil }
        return port
    }
}
