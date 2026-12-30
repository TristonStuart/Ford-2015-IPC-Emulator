import AppKit
import Darwin
import UniformTypeIdentifiers

/// Save a snapshot of the simulated serial chip only. The original
/// firmware profile and its input files are always read-only.
enum ChipEncoding: String {
    case logical = "Logical"
    case physical = "Physical"
    var command: String { "chip " + rawValue.lowercased() }
}

struct ChipCopy {
    let format: ChipEncoding
    let destination: URL

    @MainActor
    static func choose(_ encoding: ChipEncoding, tick: Int) -> ChipCopy? {
        let panel = NSSavePanel()
        panel.title = "Save Virtual EEPROM"
        panel.nameFieldStringValue = "Virtual-EEPROM-\(encoding.rawValue.lowercased())-\(tick).bin"
        panel.allowedContentTypes = [UTType(filenameExtension: "bin") ?? .data]
        panel.message = "\(encoding.rawValue) polarity. Only committed words are saved. Choose a new filename. The image may contain personal vehicle data."
        guard panel.runModal() == .OK, let url = panel.url else { return nil }
        return ChipCopy(format: encoding, destination: url)
    }

    func save(_ frame: Reading) throws {
        guard let data = frame.chip, data.count == 2048,
              frame.fields["chipFormat"] == format.rawValue else {
            throw LinkError.issue("Missing or incomplete virtual EEPROM reply.")
        }
        let fd = destination.withUnsafeFileSystemRepresentation { path -> Int32 in
            guard let path else { return -1 }
            return Darwin.open(path, O_WRONLY | O_CREAT | O_EXCL | O_CLOEXEC, 0o600)
        }
        guard fd >= 0 else {
            if errno == EEXIST { throw LinkError.issue("Choose a new file for the virtual EEPROM copy.") }
            throw LinkError.issue("Could not create the virtual EEPROM file. " + String(cString: strerror(errno)))
        }
        let file = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
        try file.write(contentsOf: data)
        try file.synchronize()
        try file.close()
    }
}
