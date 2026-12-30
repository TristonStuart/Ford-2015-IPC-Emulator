import AppKit
import UniformTypeIdentifiers

/// Save a committed virtual memory snapshot. The original
/// firmware profile and its input files are always read-only.
enum ChipEncoding: String {
    case logical = "Logical"
    case physical = "Physical"
    case dataFlash = "DataFlash"
    var command: String { self == .dataFlash ? "chip dflash" : "chip " + rawValue.lowercased() }
    var byteCount: Int { self == .dataFlash ? 65_536 : 2048 }
}

struct ChipCopy {
    let format: ChipEncoding
    let destination: URL

    @MainActor
    static func choose(_ encoding: ChipEncoding, tick: Int) -> ChipCopy? {
        let panel = NSSavePanel()
        let flash = encoding == .dataFlash
        panel.title = flash ? "Save Virtual Data Flash" : "Save Virtual EEPROM"
        panel.nameFieldStringValue = flash ? "Virtual-DataFlash-\(tick).bin"
            : "Virtual-EEPROM-\(encoding.rawValue.lowercased())-\(tick).bin"
        panel.allowedContentTypes = [UTType(filenameExtension: "bin") ?? .data]
        let contents = flash ? "64 KiB of committed data flash." : "\(encoding.rawValue) polarity. Only committed words are saved."
        panel.message = contents + " Choose a new filename. The image may contain personal vehicle data."
        guard panel.runModal() == .OK, let url = panel.url else { return nil }
        return ChipCopy(format: encoding, destination: url)
    }

    func save(_ frame: Reading) throws {
        guard let data = frame.chip, data.count == format.byteCount,
              frame.fields["chipFormat"] == format.rawValue else {
            throw LinkError.issue("Missing or incomplete virtual memory reply.")
        }
        let file = try createPrivateOutput(destination)
        try file.write(contentsOf: data)
        try file.synchronize()
        try file.close()
    }
}
