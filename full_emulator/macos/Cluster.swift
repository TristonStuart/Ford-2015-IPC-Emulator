// Original dial printing and bezels in a 1600 by 660 design space.
// The only variable instrument inputs are the MCU outputs and the LCD.
import AppKit
import CoreText
import SwiftUI

private func color(_ rgb: Int, _ alpha: CGFloat = 1) -> CGColor {
    CGColor(
        srgbRed: CGFloat((rgb >> 16) & 255) / 255, green: CGFloat((rgb >> 8) & 255) / 255,
        blue: CGFloat(rgb & 255) / 255, alpha: alpha)
}
private func radians(_ a: CGFloat) -> CGFloat { a * .pi / 180 }
private func point(_ radius: CGFloat, _ angle: CGFloat) -> CGPoint {
    CGPoint(x: sin(radians(angle)) * radius, y: -cos(radians(angle)) * radius)
}
private func box(_ x: CGFloat, _ y: CGFloat, _ r: CGFloat) -> CGRect {
    CGRect(x: x - r, y: y - r, width: r * 2, height: r * 2)
}
private struct Pen {
    let c: CGContext
    func local(_ x: CGFloat = 0, _ y: CGFloat = 0, _ angle: CGFloat = 0, _ draw: () -> Void) {
        c.saveGState()
        c.translateBy(x: x, y: y)
        c.rotate(by: radians(angle))
        draw()
        c.restoreGState()
    }
    func stroke(_ a: CGPoint, _ b: CGPoint, _ width: CGFloat, _ ink: CGColor) {
        c.beginPath()
        c.move(to: a)
        c.addLine(to: b)
        c.setStrokeColor(ink)
        c.setLineWidth(width)
        c.strokePath()
    }
    func arc(_ r: CGFloat, _ a: CGFloat, _ b: CGFloat, _ width: CGFloat, _ ink: CGColor) {
        c.beginPath()
        c.addArc(
            center: .zero, radius: r, startAngle: radians(a - 90), endAngle: radians(b - 90), clockwise: false
        )
        c.setStrokeColor(ink)
        c.setLineWidth(width)
        c.strokePath()
    }
    func disk(_ radius: CGFloat, _ ink: CGColor) {
        c.setFillColor(ink)
        c.fillEllipse(in: box(0, 0, radius))
    }
    func gradient(_ colors: [CGColor]) -> CGGradient {
        CGGradient(
            colorsSpace: CGColorSpace(name: CGColorSpace.sRGB)!, colors: colors as CFArray, locations: nil)!
    }
    func linear(_ path: CGPath, _ colors: [CGColor], _ from: CGPoint, _ to: CGPoint) {
        local {
            c.addPath(path)
            c.clip()
            c.drawLinearGradient(
                gradient(colors), start: from, end: to,
                options: [.drawsBeforeStartLocation, .drawsAfterEndLocation])
        }
    }
    func steel(_ r: CGFloat, _ colors: [Int]) {
        linear(
            CGPath(ellipseIn: box(0, 0, r), transform: nil), colors.map { color($0) },
            CGPoint(x: -r * 0.28, y: -r), CGPoint(x: r * 0.28, y: r))
    }
    func metal(_ radius: CGFloat, _ thickness: CGFloat, _ shift: CGFloat) {
        // Specular bands follow the ring, with a bright lip at each edge.
        let stops: [CGFloat] = [
            0.28, 0.49, 0.96, 0.68, 0.27, 0.17, 0.43, 0.82, 0.52, 0.30, 0.48, 0.96, 0.78, 0.32, 0.13, 0.28,
        ]
        local(0, 0, shift) {
            for i in 0..<720 {
                let k = CGFloat(i) * CGFloat(stops.count - 1) / 720
                let t = k - floor(k)
                let value = stops[Int(k)] * (1 - t) + stops[Int(k) + 1] * t
                let shade = CGColor(
                    srgbRed: value * 0.96, green: value * 0.98, blue: min(1, value * 1.04), alpha: 1)
                arc(radius, CGFloat(i) / 2, CGFloat(i) / 2 + 0.78, thickness, shade)
            }
        }
    }
    func text(
        _ s: String, _ x: CGFloat, _ y: CGFloat, _ size: CGFloat, _ ink: CGColor,
        face: String = "DINAlternate-Bold", tracking: CGFloat = 0
    ) {
        let attributes: [NSAttributedString.Key: Any] = [
            .font: NSFont(name: face, size: size) ?? NSFont.systemFont(ofSize: size, weight: .medium),
            .foregroundColor: NSColor(cgColor: ink)!, .kern: tracking,
        ]
        let line = CTLineCreateWithAttributedString(NSAttributedString(string: s, attributes: attributes))
        let bounds = CTLineGetBoundsWithOptions(line, .useGlyphPathBounds)
        local(x, y) {
            c.scaleBy(x: 1, y: -1)
            c.textMatrix = .identity
            c.textPosition = CGPoint(x: -bounds.midX, y: -bounds.midY)
            CTLineDraw(line, c)
        }
    }
    func curved(_ s: String, _ radius: CGFloat, _ sweep: CGFloat, _ size: CGFloat, _ ink: CGColor) {
        let chars = Array(s)
        let step = sweep / CGFloat(chars.count - 1)
        for (i, ch) in chars.enumerated() {
            local(0, 0, CGFloat(i) * step - sweep / 2) {
                text(String(ch), 0, -radius, size, ink, face: "HelveticaNeue-Medium")
            }
        }
    }
    func warning(_ name: String, _ x: CGFloat, _ y: CGFloat, _ size: CGFloat, _ ink: CGColor) {
        local(x, y) {
            c.scaleBy(x: size / 26, y: size / 26)
            c.setLineCap(.round)
            c.setLineJoin(.round)
            c.setFillColor(ink)
            c.setStrokeColor(ink)
            func line(_ points: [(CGFloat, CGFloat)], _ width: CGFloat = 2.5) {
                c.setLineWidth(width)
                c.beginPath()
                for (i, p) in points.enumerated() {
                    let z = CGPoint(x: p.0, y: p.1)
                    if i == 0 { c.move(to: z) } else { c.addLine(to: z) }
                }
                c.strokePath()
            }
            switch name {
            case "engine":
                line([
                    (-12, -5), (-8, -5), (-5, -9), (6, -9), (10, -5), (10, 0), (13, 0), (15, -4), (18, -4),
                    (18, 9), (15, 9), (13, 5), (10, 5), (10, 11), (-4, 11), (-9, 6), (-12, 6), (-12, -5),
                ])
                line([(-16, -4), (-16, 6)])
                line([(-16, 0), (-12, 0)])
                line([(-4, -13), (5, -13)])
                line([(0, -13), (0, -9)])
            case "belt":
                c.fillEllipse(in: box(0, -10, 3.6))
                line([(-6, 10), (-6, 1), (-5, -3), (-3, -4), (3, -4), (5, -3), (6, 1), (6, 10)], 3.8)
                line([(-2, -3), (-2, 5), (2, 5), (2, -3)], 3.9)
                c.setStrokeColor(color(0x121418))
                line([(-9, 8), (9, -6)], 4.5)
                line([(-10, 8), (0, 6), (10, 8)], 4.5)
                c.setStrokeColor(ink)
                line([(-9, 8), (9, -6)], 2)
                line([(-10, 8), (0, 6), (10, 8)], 2.3)
                line([(-5, 10), (-5, 13)], 3)
                line([(5, 10), (5, 13)], 3)
            case "bag":
                c.fillEllipse(in: box(-8, -7, 6))
                c.fillEllipse(in: box(9, -9, 3.6))
                line([(8, -3), (5, 4), (-5, 3), (-9, 11)], 4)
                line([(14, -3), (10, 9), (0, 9)], 2.5)
            case "parking":
                line([(-4, -8), (-4, 8)])
                line([(4, -8), (4, 8)])
                line([(-4, -8), (-8, -6), (-9, 0), (-8, 6), (-4, 8)])
                line([(4, -8), (8, -6), (9, 0), (8, 6), (4, 8)])
                for side: CGFloat in [-1, 1] {
                    for t: CGFloat in [-1, 0, 1] { line([(side * 12, t * 5), (side * 17, t * 8)], 1.9) }
                }
            default: break
            }
        }
    }
    func symbol(
        _ name: String, _ fallback: String, _ x: CGFloat, _ y: CGFloat, _ size: CGFloat, _ ink: CGColor
    ) {
        if ["engine", "belt", "bag", "parking"].contains(name) {
            warning(name, x, y, size, ink)
            return
        }
        let configuration = NSImage.SymbolConfiguration(pointSize: size, weight: .medium)
        guard
            let source = NSImage(systemSymbolName: name, accessibilityDescription: nil)?
                .withSymbolConfiguration(configuration),
            let glyph = source.cgImage(forProposedRect: nil, context: nil, hints: nil)
        else {
            text(fallback, x, y, size * 0.75, ink)
            return
        }
        let aspect = CGFloat(glyph.width) / CGFloat(glyph.height)
        let bounds = CGRect(x: -size * aspect / 2, y: -size / 2, width: size * aspect, height: size)
        local(x, y) {
            c.scaleBy(x: 1, y: -1)
            c.clip(to: bounds, mask: glyph)
            c.setFillColor(ink)
            c.fill(bounds)
        }
    }
    func image(_ frame: CGImage, _ rect: CGRect) {
        local(rect.minX, rect.maxY) {
            c.scaleBy(x: 1, y: -1)
            c.interpolationQuality = .high
            c.draw(frame, in: CGRect(origin: .zero, size: rect.size))
        }
    }
}

private struct Instrument {
    let pen: Pen
    let gt350: Bool
    let lit: Bool
    let lighting: PanelLighting?
    static let window = CGRect(x: 592, y: 162, width: 416, height: 416 * 272 / 480)
    var c: CGContext { pen.c }
    var light: CGColor { color(lit ? 0xf1f6ff : 0xb0b4ba) }
    var detail: CGColor { color(lit ? 0xd0d9e4 : 0x858990) }
    var red: CGColor { color(lit ? 0xff3b32 : 0xa52924) }
    func ring() {
        c.setShadow(offset: CGSize(width: 0, height: -9), blur: 18, color: color(0x000000, 0.8))
        pen.disk(292, color(0x060708))
        c.setShadow(offset: .zero, blur: 0, color: nil)
        pen.steel(289, [0x45494d, 0x181a1d, 0x0c0d0f, 0x232428])
        pen.disk(283, color(0x030405))
        pen.metal(277, 9, 8)
        pen.arc(281, 0, 360, 1.4, color(0xb6c1ca))
        pen.metal(271, 5, 172)
        pen.disk(268, color(0x030407))
        pen.steel(265, [0x040506, 0x0b0e13, 0x262b31, 0x08090a])
        pen.disk(252, color(0x020304))
        pen.arc(251, 0, 360, 1.5, color(0x50565c, 0.7))
        let tones =
            gt350 ? [0x171b21, 0x12161b, 0x0c0f13, 0x060709] : [0x242427, 0x1e2023, 0x17191b, 0x090a0c]
        pen.local {
            c.addEllipse(in: box(0, 0, 248))
            c.clip()
            c.drawRadialGradient(
                pen.gradient(tones.map { color($0) }), startCenter: CGPoint(x: 0, y: 38), startRadius: 32,
                endCenter: .zero, endRadius: 247,
                options: [.drawsBeforeStartLocation, .drawsAfterEndLocation])
        }
        pen.arc(222, -120.5, 120.5, 42, color(0x040507, 0.6))
        pen.arc(200, -120, 120, 1.4, color(0x757c84, 0.72))
        pen.arc(241, -120, 120, 1, color(0x727983, 0.58))
        pen.arc(240, 127, 233, 1, color(0x383f46))
    }
    func face(speed: Bool) {
        ring()
        let face = speed ? lighting?.right : lighting?.left
        let light = face?.ink() ?? self.light
        let detail = face?.ink(scale: 0.78) ?? self.detail
        if let face, face.energized {
            // Static artwork is cached until a measured drive changes.
            c.saveGState()
            c.addEllipse(in: box(0, 0, 248))
            c.clip()
            let wash = pen.gradient([face.ink(alpha: 0), face.ink(alpha: 0.09), face.ink(alpha: 0.02)])
            c.drawRadialGradient(wash, startCenter: .zero, startRadius: 70,
                endCenter: .zero, endRadius: 250, options: [])
            c.restoreGState()
            c.setShadow(offset: .zero, blur: 5.2, color: face.ink(alpha: 0.42))
        }
        let count = speed ? (gt350 ? 10 : 8) : (gt350 ? 9 : 8)
        let start: CGFloat = -120
        let redStart: CGFloat = speed ? 999 : start + 240 * (gt350 ? 8.25 / 9 : 6.5 / 8)
        let steps = speed ? 4 : 5
        for i in 0...count * steps {
            let angle = start + CGFloat(i) * 240 / CGFloat(count * steps)
            if angle >= redStart { continue }
            let major = i % steps == 0
            let middle = speed && i % steps == 2
            pen.stroke(
                point(major ? 201 : middle ? 211 : 220, angle), point(237, angle),
                major ? (gt350 ? 6.6 : 5.5) : 2.5, major ? light : detail)
        }
        if !speed {
            let length: CGFloat = gt350 ? 2.25 : 2.45
            var angle = redStart + 0.7
            while angle <= 120 {
                pen.stroke(point(203, angle - 1.6), point(237, angle), gt350 ? 5 : 4.6, gt350 ? red : light)
                angle += length
            }
            pen.arc(gt350 ? 197 : 140, redStart, 120, gt350 ? 3.5 : 7.5, red)
            if !gt350 {
                pen.arc(154, redStart, 120, 2, detail)
                pen.stroke(point(139, redStart), point(199, redStart), 2, detail)
            }
        }
        for index in 0...count {
            let value = speed ? index * 20 : index
            let angle = start + CGFloat(index) * 240 / CGFloat(count)
            let center = point(speed ? 169 : 174, angle)
            let font: CGFloat = speed ? (gt350 ? 32 : 36) : (gt350 ? 37 : 41)
            pen.text(String(value), center.x, center.y, font, light)
        }
        if speed {
            let km = gt350 ? 320 : 260
            let ink = gt350 ? color(lit ? 0xe5796f : 0x965550) : detail
            for j in 1...km / 10 {
                let a = start + min(CGFloat(j * 10) / CGFloat(count * 20) / 1.609344, 1) * 240
                pen.stroke(point(j % 2 == 0 ? 89 : 95, a), point(101, a), 1.9, ink)
                if j % 2 == 0 {
                    let center = point(120, a)
                    pen.text(String(j * 10), center.x, center.y, gt350 ? 15.8 : 18.6, ink)
                }
            }
            if !gt350 { pen.curved("GROUND SPEED", 139, 47, 13, light) }
            pen.text("km/h", 0, -72, 15, ink, face: "HelveticaNeue-Medium", tracking: 0.6)
            pen.text("MPH", 0, 79, 20, light, tracking: 2)
        } else {
            if gt350 {
                pen.text("RPM", 0, -119, 20, light, tracking: 1.3)
            } else {
                pen.curved("REVOLUTIONS PER MINUTE", 137, 98, 14, light)
            }
            pen.text("× 1000", 0, gt350 ? -98 : -116, 16, detail, face: "HelveticaNeue-Medium", tracking: 0.9)
        }
        pen.local(0, 139) {
            pen.arc(86, 138, 222, 2.1, detail)
            if !speed { pen.arc(86, 138, 148, 4, red) }
            for i in 0...4 {
                let a = CGFloat(138 + 21 * i)
                pen.stroke(point(i % 2 == 0 ? 74 : 80, a), point(92, a), i % 2 == 0 ? 3 : 1.6, detail)
            }
            pen.text(speed ? "E" : "C", -75, 57, 23, light)
            pen.text(speed ? "F" : "H", 75, 57, 23, light)
            pen.symbol(speed ? "fuelpump.fill" : "thermometer.medium", "", speed ? -65 : 65, 15, 25, detail)
        }
    }
    func housing() {
        let path = CGMutablePath()
        path.move(to: CGPoint(x: 280, y: 60))
        path.addCurve(
            to: CGPoint(x: 1320, y: 60), control1: CGPoint(x: 594, y: 15), control2: CGPoint(x: 1006, y: 15))
        path.addLine(to: CGPoint(x: 1330, y: 606))
        path.addCurve(
            to: CGPoint(x: 270, y: 606), control1: CGPoint(x: 1040, y: 574), control2: CGPoint(x: 560, y: 574)
        )
        path.closeSubpath()
        pen.linear(
            path, [0x171b1e, 0x0a0c0e, 0x050607, 0x0e1013].map { color($0) }, CGPoint(x: 800, y: 30),
            CGPoint(x: 800, y: 600))
        let bezel = Self.window.insetBy(dx: -10, dy: -10)
        let frame = CGPath(roundedRect: bezel, cornerWidth: 6, cornerHeight: 6, transform: nil)
        pen.linear(
            frame, [0x060708, 0x020203, 0x101316, 0x24272b].map { color($0) }, CGPoint(x: 0, y: bezel.minY),
            CGPoint(x: 0, y: bezel.maxY))
        c.setFillColor(color(0x010203))
        c.fill(Self.window.insetBy(dx: -2, dy: -2))
        for side in [false, true] {
            pen.local(side ? 1300 : 300, 330) { face(speed: side) }
        }
    }
    func needle(_ degrees: CGFloat, small: Bool) {
        pen.local(0, 0, degrees) {
            let length: CGFloat = small ? 90 : 231
            let hub: CGFloat = small ? 21 : 33
            c.setShadow(offset: CGSize(width: 4, height: -5), blur: 6, color: color(0, 0.84))
            pen.steel(hub + 2, [0x08090a, 0x35383b, 0x0c0d10])
            pen.disk(hub - 3, color(0x101215))
            let shaft = CGMutablePath()
            let half: CGFloat = small ? 7 : 11
            shaft.move(to: CGPoint(x: -half, y: small ? 12 : 54))
            shaft.addLine(to: CGPoint(x: -4, y: -length))
            shaft.addLine(to: CGPoint(x: 4, y: -length))
            shaft.addLine(to: CGPoint(x: half, y: small ? 12 : 54))
            shaft.closeSubpath()
            pen.linear(
                shaft, [0x111316, 0x515358, 0x25262a, 0x0b0d10].map { color($0) }, CGPoint(x: -half, y: 0),
                CGPoint(x: half, y: 0))
            c.setShadow(offset: .zero, blur: lit ? 7 : 0, color: lit ? color(0xff1805, 0.67) : nil)
            let insert = CGMutablePath()
            let near: CGFloat = small ? -22 : -77
            let w: CGFloat = small ? 2.7 : 4.8
            insert.move(to: CGPoint(x: -w, y: near))
            insert.addLine(to: CGPoint(x: -2, y: 3 - length))
            insert.addLine(to: CGPoint(x: 2, y: 3 - length))
            insert.addLine(to: CGPoint(x: w, y: near))
            insert.closeSubpath()
            let ink =
                lit
                ? [0x981716, 0xff3c25, 0xffb099, 0xff4026, 0x9a0a0d]
                : [0x520b0b, 0xbd3024, 0xe04f3c, 0x9a180f]
            pen.linear(insert, ink.map { color($0) }, CGPoint(x: -w, y: 0), CGPoint(x: w, y: 0))
            c.setShadow(offset: .zero, blur: 0, color: nil)
            pen.steel(hub - 9, [0x414246, 0x222427, 0x18191d])
        }
    }
    func signals(_ r: Reading) {
        if let image = r.image { pen.image(image, Self.window) }
        let flag = r["lamps"]
        for i in 0..<5 {
            let v = r["gear\(i)"]
            if v > 0 {
                pen.text(
                    ["P", "R", "N", "D", "S"][i], CGFloat(704 + 48 * i), 500, 28,
                    v == 2 ? color(0xff5345) : light)
            }
        }
        let violet = color(0xf5b328)
        let stop = color(0xff3e2d)
        let green = color(0x43e681)
        let icons: [(String, String, CGFloat, CGFloat, CGFloat, CGColor)] = [
            ("abs.brakesignal", "ABS", 230, 274, 30, violet),
            ("exclamationmark.brakesignal", "BRAKE", 207, 323, 27, stop),
            ("engine", "MIL", 366, 279, 23, violet), ("bag", "SRS", 290, 256, 27, stop),
            ("belt", "BELT", 382, 325, 30, stop),
            ("exclamationmark.tirepressure", "TPMS", 376, 378, 26, violet),
            ("car.rear.and.tire.marks.slash", "TC OFF", 662, 501, 26, violet),
            ("car.rear.and.tire.marks", "TC", 938, 501, 26, violet),
            ("headlight.high.beam.fill", "HIGH", 215, 396, 25, color(0x4196ff)),
            ("headlight.fog.fill", "FOG", 290, 401, 23, green),
            ("parking", "P", 328, 399, 21, green),
            ("arrowshape.left.fill", "←", 622, 462, 39, green),
            ("arrowshape.right.fill", "→", 978, 462, 39, green),
        ]
        for (i, entry) in icons.enumerated() where flag & (1 << i) != 0 {
            let (name, string, x, y, size, col) = entry
            pen.symbol(name, string, x, y, size, col)
        }
        // [ASSUMPTION DIAL-01] Approximate GT shaft travel. GT350 changes
        // only the printed scale. Neither overlay reads the PCM inputs.
        func fraction(_ i: Int, _ limit: CGFloat, _ zero: CGFloat = 0) -> CGFloat {
            max(0, min(1, (CGFloat(r["m\(i)"]) - zero) / limit))
        }
        pen.local(300, 330) {
            needle(-120 + 240 * fraction(3, 40922, 256), small: false)
            pen.local(0, 139) { needle(222 - 84 * fraction(2, 15607), small: true) }
        }
        pen.local(1300, 330) {
            needle(-120 + 240 * fraction(0, 41082, 256), small: false)
            pen.local(0, 139) { needle(222 - 84 * fraction(1, 15945), small: true) }
        }
    }
}

final class InstrumentView: NSView {
    override var isFlipped: Bool { true }
    var gt350 = false
    var lit = false
    var reading = Reading()
    private var background: CGImage?
    private var lighting: PanelLighting?
    func update(_ r: Reading, _ sport: Bool, _ powered: Bool) {
        let levels = PanelLighting(r)
        if gt350 != sport || lit != powered || lighting != levels { background = nil }
        lighting = levels
        reading = r
        gt350 = sport
        lit = powered
        needsDisplay = true
    }
    override func draw(_ dirtyRect: NSRect) {
        guard let c = NSGraphicsContext.current?.cgContext else { return }
        let scale = min(bounds.width / 1600, bounds.height / 660)
        c.saveGState()
        defer { c.restoreGState() }
        c.translateBy(x: (bounds.width - 1600 * scale) / 2, y: (bounds.height - 660 * scale) / 2)
        c.scaleBy(x: scale, y: scale)
        if background == nil,
            let surface = CGContext(
                data: nil, width: 3200, height: 1320, bitsPerComponent: 8, bytesPerRow: 0,
                space: CGColorSpace(name: CGColorSpace.sRGB)!,
                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
        {
            surface.translateBy(x: 0, y: 1320)
            surface.scaleBy(x: 2, y: -2)
            Instrument(pen: Pen(c: surface), gt350: gt350, lit: lit, lighting: lighting).housing()
            background = surface.makeImage()
        }
        let pen = Pen(c: c)
        if let backing = background { pen.image(backing, CGRect(x: 0, y: 0, width: 1600, height: 660)) }
        Instrument(pen: pen, gt350: gt350, lit: lit, lighting: lighting).signals(reading)
    }
}
struct Cluster: NSViewRepresentable {
    let sample: Reading
    let gt350: Bool
    let lit: Bool
    func makeNSView(context: Context) -> InstrumentView { InstrumentView() }
    func updateNSView(_ view: InstrumentView, context: Context) { view.update(sample, gt350, lit) }
}
