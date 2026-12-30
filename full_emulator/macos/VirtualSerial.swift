import Darwin
import Foundation

// A local pseudo-terminal pair. The app retains the master only. No
// physical port, socket or network adapter is ever opened by this class.
final class VirtualSerial {
    enum Event {
        case state(String, Bool, Int, String)
        case bytes(Data, Int)
    }
    var emit: ((Event) -> Void)?
    private var master: Int32 = -1
    private var timer: DispatchSourceTimer?
    private var output = Data()
    private var generation = 0
    private var attached = false
    private var device: FR33VirtualPort?
    private(set) var path = ""
    var isOpen: Bool { master >= 0 }
    private func report(_ detail: String = "") {
        emit?(.state(path, attached, generation, detail))
    }
    private func failure(_ reason: String) {
        let message = String(cString: strerror(errno))
        close(reason + " (" + message + ")")
    }
    func open() {
        guard master == -1 else {
            report()
            return
        }
        if let existing = FR33VirtualPort.active(), existing.pid != getpid() {
            // [RESTRICTION PTY-03] One discovery record per local user.
            report("Another FR33 window is already providing a virtual adapter.")
            return
        }
        var peer: Int32 = -1
        var label = [CChar](repeating: 0, count: 1024)
        guard openpty(&master, &peer, &label, nil, nil) == 0 else {
            failure("Could not create a virtual serial port")
            return
        }
        defer { Darwin.close(peer) }
        path = String(cString: label)
        var settings = termios()
        var info = stat()
        guard fchmod(peer, 0o600) == 0, fstat(peer, &info) == 0, info.st_uid == getuid(),
            fcntl(master, F_SETFD, FD_CLOEXEC) == 0, fcntl(master, F_SETFL, O_NONBLOCK) == 0,
            tcgetattr(peer, &settings) == 0
        else {
            failure("Could not prepare serial port")
            return
        }
        cfmakeraw(&settings)
        settings.c_cflag |= tcflag_t(CS8 | CLOCAL | CREAD)
        guard cfsetspeed(&settings, 115200) == 0, tcsetattr(peer, TCSANOW, &settings) == 0 else {
            failure("Could not configure the serial port")
            return
        }
        let port = FR33VirtualPort(
            path: path, pid: getpid(), device: info.st_rdev, instance: UUID().uuidString)
        device = port
        do {
            try JSONEncoder().encode(port).write(to: FR33VirtualPort.record, options: .atomic)
        } catch {
            close("Could not publish the local port. " + error.localizedDescription)
            return
        }
        generation += 1
        let source = DispatchSource.makeTimerSource(queue: .main)
        source.schedule(deadline: .now() + 0.01, repeating: .milliseconds(8), leeway: .milliseconds(2))
        source.setEventHandler { [weak self] in self?.pump() }
        timer = source
        source.resume()
        report()
    }
    func close(_ reason: String = "") {
        timer?.cancel()
        timer = nil
        if let d = device, FR33VirtualPort.active()?.instance == d.instance {
            try? FileManager.default.removeItem(at: FR33VirtualPort.record)
        }
        device = nil
        if master >= 0 {
            Darwin.close(master)
            master = -1
        }
        output.removeAll()
        path = ""
        attached = false
        generation += 1
        report(reason)
    }
    func enqueue(_ bytes: Data, session: Int) {
        guard attached, session == generation, !bytes.isEmpty else { return }
        // [RESTRICTION PTY-01] This 64 KiB bound belongs to the Mac host.
        // Closing a slow client here says nothing about device-side buffering.
        guard output.count + bytes.count <= 65536 else {
            close("[PTY-01] Local output queue full. Port closed.")
            return
        }
        output.append(bytes)
        flush()
    }
    private func flush() {
        if output.isEmpty || master < 0 { return }
        let count = output.withUnsafeBytes { Darwin.write(master, $0.baseAddress!, $0.count) }
        if count > 0 {
            output.removeFirst(count)
        } else if count < 0 && errno != EWOULDBLOCK && errno != EINTR && errno != EIO {
            failure("Serial write failed")
        }
    }
    private func pump() {
        guard master >= 0 else { return }
        var event = pollfd(fd: master, events: Int16(POLLIN | POLLOUT), revents: 0)
        let result = poll(&event, 1, 0)
        if result < 0 {
            if errno != EINTR { failure("Serial poll failed") }
            return
        }
        if event.revents & Int16(POLLHUP) != 0 {
            if attached {
                attached = false
                generation += 1
                output.removeAll()
                report()
            }
            return
        }
        if event.revents & Int16(POLLERR | POLLNVAL) != 0 {
            close("Serial endpoint unavailable.")
            return
        }
        if !attached && event.revents & Int16(POLLIN | POLLOUT) != 0 {
            attached = true
            generation += 1
            report()
        }
        if event.revents & Int16(POLLIN) != 0 {
            var buf = [UInt8](repeating: 0, count: 4096)
            let n = Darwin.read(master, &buf, buf.count)
            if n > 0 {
                // [RESTRICTION PTY-02] Prevent an unconfigured terminal echoing responses back
                // to the adapter. A serial client sets this end to raw.
                var settings = termios()
                if tcgetattr(master, &settings) == 0 && settings.c_lflag & tcflag_t(ECHO | ICANON) != 0 {
                    close("Use raw serial mode (115200, 8N1) and reopen the port.")
                    return
                }
                emit?(.bytes(Data(buf.prefix(n)), generation))
            } else if n < 0 && errno != EWOULDBLOCK && errno != EINTR && errno != EIO {
                failure("Serial read failed")
            }
        }
        flush()
    }
    deinit { close() }
}
