// Original dial printing and bezels in a 1600 by 660 design space.
// The only variable instrument inputs are the MCU outputs and the LCD.
import AppKit
import CoreText
import SwiftUI

func color(_ rgb: Int, _ alpha: CGFloat = 1) -> CGColor {
    CGColor(
        srgbRed: CGFloat((rgb >> 16) & 255) / 255, green: CGFloat((rgb >> 8) & 255) / 255,
        blue: CGFloat(rgb & 255) / 255, alpha: alpha)
}
private func radians(_ a: CGFloat) -> CGFloat { a * .pi / 180 }
private func point(_ radius: CGFloat, _ angle: CGFloat) -> CGPoint {
    CGPoint(x: sin(radians(angle)) * radius, y: -cos(radians(angle)) * radius)
}
func box(_ x: CGFloat, _ y: CGFloat, _ r: CGFloat) -> CGRect {
    CGRect(x: x - r, y: y - r, width: r * 2, height: r * 2)
}
struct Pen {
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
        face: String = "DINAlternate-Bold", tracking: CGFloat = 0, stretch: CGFloat = 1
    ) {
        let attributes: [NSAttributedString.Key: Any] = [
            .font: NSFont(name: face, size: size) ?? NSFont.systemFont(ofSize: size, weight: .medium),
            .foregroundColor: NSColor(cgColor: ink)!, .kern: tracking,
        ]
        let line = CTLineCreateWithAttributedString(NSAttributedString(string: s, attributes: attributes))
        let bounds = CTLineGetBoundsWithOptions(line, .useGlyphPathBounds)
        local(x, y) {
            c.scaleBy(x: stretch, y: -1)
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
    func image(_ frame: CGImage, _ rect: CGRect) {
        local(rect.minX, rect.maxY) {
            c.scaleBy(x: 1, y: -1)
            c.interpolationQuality = .high
            c.draw(frame, in: CGRect(origin: .zero, size: rect.size))
        }
    }
}

// [ASSUMPTION DIAL-02] Printing only. The Shelby scale is 0–9 with
// 500 RPM ticks. The nominal 8,250 mark is above the 8,000 tick in
// value and one quarter of a division toward 9. No limiter is applied.
struct DialScale {
    static let start: CGFloat = -120
    static let end: CGFloat = 120
    static let sweep = end - start
    let speed: Bool
    let gt350: Bool
    var count: Int { speed ? (gt350 ? 10 : 8) : (gt350 ? 9 : 8) }
    var subdivisions: Int { gt350 ? 2 : 4 }
    var divisions: Int { count * subdivisions }
    func angle(at index: Int) -> CGFloat {
        Self.start + Self.sweep * CGFloat(index) / CGFloat(divisions)
    }
    var redline: CGFloat { Self.start + Self.sweep * (gt350 ? 8250.0 / 9000.0 : 6500.0 / 8000.0) }
}

private struct Instrument {
    static let minorPivot: CGFloat = 139
    let pen: Pen
    let gt350: Bool
    let lit: Bool
    let lighting: PanelLighting?
    let ambient: CabinLight?
    static let window = CGRect(x: 592, y: 162, width: 416, height: 416 * 272 / 480)
    var c: CGContext { pen.c }
    var light: CGColor { color(lit ? 0xf1f6ff : 0x8c9196) }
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
    // A diagonal screen-printed stripe has a constant slope across the
    // whole band. Clipping it to the sector preserves the end ticks.
    func warningBand(_ scale: DialScale, ink: CGColor) {
        let start = scale.redline
        let end = DialScale.end
        let inner: CGFloat = gt350 ? 209 : 205
        let outer: CGFloat = 238
        pen.local {
            let sector = CGMutablePath()
            sector.addArc(
                center: .zero, radius: outer, startAngle: radians(start - 90),
                endAngle: radians(end - 90), clockwise: false)
            sector.addArc(
                center: .zero, radius: inner, startAngle: radians(end - 90),
                endAngle: radians(start - 90), clockwise: true)
            sector.closeSubpath()
            c.addPath(sector)
            c.clip()
            let base = gt350 ? red : ink
            c.setFillColor(base.copy(alpha: gt350 ? 0.18 : 0.065)!)
            c.fill(sector.boundingBox)
            // Step perpendicular to the printed hatch, not around the pivot.
            let slope: CGFloat = gt350 ? 1.19 : 0.64
            let pitch: CGFloat = gt350 ? 10.8 : 10.5
            let width: CGFloat = gt350 ? 4.55 : 5
            for y in stride(from: CGFloat(-120), through: 235, by: pitch) {
                pen.stroke(
                    CGPoint(x: 145, y: y + slope * 75),
                    CGPoint(x: 245, y: y - slope * 25), width, base)
            }
        }
        if !gt350 {
            pen.arc(130, start, end, 7.5, red)
            pen.arc(141, start, end, 2, color(0xe5e8ec, 0.44))
            pen.stroke(point(140, start), point(200, start), 2, color(0xe5e8ec, 0.5))
        }
    }

    func face(speed: Bool) {
        ring()
        let face = speed ? lighting?.right : lighting?.left
        let light = face?.ink() ?? self.light
        let detail = face?.ink(scale: 0.87) ?? self.detail
        let scale = DialScale(speed: speed, gt350: gt350)
        if let face, face.energized {
            // Diffuse backlight inside the face and a very narrow reflection
            // in the gauge well. The polished metal itself stays neutral.
            pen.local {
                c.addEllipse(in: box(0, 0, 264))
                c.clip()
                let wash = pen.gradient([
                    face.ink(alpha: 0), face.ink(alpha: 0.035),
                    face.ink(alpha: 0.084), face.ink(alpha: 0.022),
                ])
                c.drawRadialGradient(
                    wash, startCenter: .zero, startRadius: 75,
                    endCenter: .zero, endRadius: 266, options: [])
                pen.arc(250, -123, 123, 1.8, face.ink(alpha: 0.20))
            }
        }
        if !speed { warningBand(scale, ink: light) }
        pen.local {
            if let face, face.energized {
                c.setShadow(offset: .zero, blur: 7.2, color: face.ink(alpha: 0.53))
            }
            for i in 0...scale.divisions {
                let a = scale.angle(at: i)
                if !speed && a > scale.redline && i < scale.divisions { continue }
                let major = i.isMultiple(of: scale.subdivisions)
                let middle = !gt350 && speed && i % scale.subdivisions == 2
                let from: CGFloat = major ? (gt350 ? 208 : 206) : middle ? 214 : 223
                pen.stroke(
                    point(from, a), point(238, a), major ? (gt350 ? 7.3 : 5.1) : 2.6,
                    major ? light : detail)
            }
            for index in 0...scale.count {
                let angle = scale.angle(at: index * scale.subdivisions)
                let center = point(speed ? (gt350 ? 177 : 171) : (gt350 ? 183 : 176), angle)
                let font: CGFloat = speed ? (gt350 ? 30 : 35) : (gt350 ? 37 : 39)
                pen.text(
                    String(speed ? index * 20 : index), center.x, center.y, font, light,
                    face: "HelveticaNeue-Medium", stretch: speed ? 1.11 : 1.12)
            }
            if speed {
                if !gt350 { pen.curved("GROUND SPEED", 138, 49, 14.5, light) }
                pen.text(
                    "MPH", -119, 49, gt350 ? 17 : 18, light,
                    face: "HelveticaNeue-Medium", tracking: 0.45)
            } else {
                if gt350 {
                    pen.text("RPM", 0, -151, 19, light, face: "HelveticaNeue-Medium", tracking: 0.9)
                } else {
                    pen.curved("REVOLUTIONS PER MINUTE", 146, 99, 15, light)
                }
                pen.text(
                    "x 1000", 0, gt350 ? -131 : -125, 16, detail,
                    face: "HelveticaNeue-Medium", tracking: 0.8)
            }
            pen.local(0, Instrument.minorPivot) {
                if speed {
                    for i in 0...4 {
                        let a = CGFloat(138 + 21 * i)
                        pen.stroke(
                            point(i % 2 == 0 ? 75 : 81, a), point(94, a),
                            i % 2 == 0 ? 3.9 : 1.9, gt350 && i == 4 ? red : light)
                    }
                } else {
                    pen.arc(85, 145, 215, 1.5, detail)
                    for a: CGFloat in [145, 215] {
                        pen.stroke(point(84, a), point(93, a), 1.6, detail)
                    }
                    pen.stroke(point(75, 222), point(96, 222), 3.8, light)
                    pen.stroke(point(75, 138), point(96, 138), 4.0, red)
                }
                pen.text(speed ? "E" : "C", -83, 57, 23, light, face: "HelveticaNeue-Medium")
                pen.text(speed ? "F" : "H", 83, 57, 23, light, face: "HelveticaNeue-Medium")
                pen.smallGaugeMark(fuel: speed, ink: detail)
            }
        }
        if speed {
            let ink = gt350 ? color(lit ? 0xe47973 : 0x87514c) : detail
            let km = gt350 ? 330 : 260
            for k in stride(from: 10, through: km, by: 10) {
                let a =
                    DialScale.start + CGFloat(k) / (1.609344 * CGFloat(scale.count * 20)) * DialScale.sweep
                let labeled = k.isMultiple(of: gt350 ? 30 : 20)
                if !gt350 {
                    pen.stroke(point(labeled ? 78 : 81, a), point(88, a), 1.65, ink)
                }
                if labeled {
                    let center = point(gt350 ? 111 : 109, a)
                    pen.text(
                        String(k), center.x, center.y, gt350 ? 16.2 : 18.2, ink,
                        face: "HelveticaNeue-Medium")
                }
            }
            pen.text("km/h", 0, -65, 15, ink, face: "HelveticaNeue-Medium", tracking: 0.6)
        }
    }
    func housing() {
        ambient?.reflect(in: c)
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
        pen.telltales(r["lamps"]) { r["gear\($0)"] }
        // [ASSUMPTION DIAL-01] Approximate GT shaft travel. GT350 changes
        // only the printed scale. Neither overlay reads the PCM inputs.
        func fraction(_ i: Int, _ limit: CGFloat, _ zero: CGFloat = 0) -> CGFloat {
            max(0, min(1, (CGFloat(r["m\(i)"]) - zero) / limit))
        }
        pen.local(300, 330) {
            needle(DialScale.start + DialScale.sweep * fraction(3, 40922, 256), small: false)
            pen.local(0, Self.minorPivot) { needle(222 - 84 * fraction(2, 15607), small: true) }
        }
        pen.local(1300, 330) {
            needle(DialScale.start + DialScale.sweep * fraction(0, 41082, 256), small: false)
            pen.local(0, Self.minorPivot) { needle(222 - 84 * fraction(1, 15945), small: true) }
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
    private var ambient: CabinLight?
    func update(_ r: Reading, _ sport: Bool, _ powered: Bool) {
        let levels = PanelLighting(r)
        let cabin = CabinLight(frame: r, active: powered, panel: levels)
        if gt350 != sport || lit != powered || lighting != levels || cabin != ambient { background = nil }
        ambient = cabin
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
            Instrument(pen: Pen(c: surface), gt350: gt350, lit: lit, lighting: lighting, ambient: ambient)
                .housing()
            background = surface.makeImage()
        }
        let pen = Pen(c: c)
        if let backing = background { pen.image(backing, CGRect(x: 0, y: 0, width: 1600, height: 660)) }
        Instrument(pen: pen, gt350: gt350, lit: lit, lighting: lighting, ambient: ambient).signals(reading)
    }
}
struct Cluster: NSViewRepresentable {
    let sample: Reading
    let gt350: Bool
    let lit: Bool
    func makeNSView(context: Context) -> InstrumentView { InstrumentView() }
    func updateNSView(_ view: InstrumentView, context: Context) { view.update(sample, gt350, lit) }
}
