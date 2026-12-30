import AppKit
import Darwin
import UniformTypeIdentifiers

/// Local artifacts never replace a previous capture or a selected input.
func createPrivateOutput(_ url: URL) throws -> FileHandle {
    let fd = url.withUnsafeFileSystemRepresentation { path -> Int32 in
        guard let path else { return -1 }
        return Darwin.open(path, O_WRONLY | O_CREAT | O_EXCL | O_CLOEXEC, 0o600)
    }
    guard fd >= 0 else {
        if errno == EEXIST { throw LinkError.issue("Choose a new file. That name is already in use.") }
        throw LinkError.issue("Could not create a new file. " + String(cString: strerror(errno)))
    }
    return FileHandle(fileDescriptor: fd, closeOnDealloc: true)
}

/// Owned by a single session queue. All appends and finalization are
/// serialized with the Rust pipe. The on-screen table is independent.
final class VirtualCapture: @unchecked Sendable {
    let url: URL
    private var file: FileHandle?
    private var header: Data?
    private var rows = 0

    init(destination: URL) throws {
        url = destination
        file = try createPrivateOutput(destination)
    }

    @MainActor static func choose() -> URL? {
        let panel = NSSavePanel()
        panel.allowedContentTypes = [.commaSeparatedText]
        panel.nameFieldStringValue = "Virtual-CAN.csv"
        panel.title = "Record virtual CAN"
        panel.message = "Record both virtual wires to a new CSV. Start before ignition for a full boot. Restoring a checkpoint ends recording. Keep personal traffic private."
        return panel.runModal() == .OK ? panel.url : nil
    }

    func append(_ reading: Reading) throws -> Int {
        guard let file, let data = reading.csv, let end = data.firstIndex(of: 10) else {
            throw LinkError.issue("Missing virtual CAN report.")
        }
        let columns = data[...end]
        if let header {
            guard columns == header else {
                throw LinkError.issue("CAN column layout changed while recording.")
            }
            try file.write(contentsOf: data.dropFirst(columns.count))
        } else {
            try file.write(contentsOf: data)
            header = columns
        }
        rows += reading["csvRows"]
        return rows
    }

    func finish() throws -> Int {
        guard let file else { return rows }
        self.file = nil
        try file.synchronize()
        try file.close()
        return rows
    }
}
