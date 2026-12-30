import CoreGraphics

// [OBSERVER LAMP-02] Bit order is ipc_core::fr33::LAMPS. All values are
// observations of the same guest pins on either face. Positions use the
// reference GT artwork and the ignition lamp check. See docs/lighting.md.
enum Telltale: Int, CaseIterable {
    case abs, brake, engine, airbag, belt, pressure, stabilityOff, stability
    case high, fog, parking, left, right

    var center: CGPoint {
        // Tach hub (300,330), speedometer hub (1300,330).
        let xy: (CGFloat, CGFloat)
        switch self {
        case .pressure: xy = (188, 272)
        case .belt: xy = (240, 250)
        case .abs: xy = (300, 252)
        case .high: xy = (188, 317)
        case .brake: xy = (201, 368)
        case .engine: xy = (363, 366)
        case .airbag: xy = (258, 401)
        case .parking: xy = (320, 400)
        case .fog: xy = (1220, 427)
        case .left: xy = (604, Self.row)
        case .right: xy = (996, Self.row)
        case .stabilityOff: xy = (657, Self.row)
        case .stability: xy = (943, Self.row)
        }
        return CGPoint(x: xy.0, y: xy.1)
    }
    static let row: CGFloat = 471
    var ink: CGColor {
        switch self {
        case .brake, .belt: return color(0xff342d)
        case .high: return color(0x4097ff)
        case .parking, .fog, .left, .right: return color(0x40e584)
        default: return color(0xffae19)
        }
    }
}

extension Pen {
    // The stencil shapes are independent of system icon availability.
    // A local coordinate system makes the two arrows exact mirrors.
    func telltales(_ bits: Int, _ gear: (Int) -> Int) {
        for lamp in Telltale.allCases where bits & (1 << lamp.rawValue) != 0 {
            let at = lamp.center
            local(at.x, at.y) {
                let ink = lamp.ink
                c.setLineCap(.round)
                c.setLineJoin(.round)
                c.setFillColor(ink)
                c.setStrokeColor(ink)
                c.setShadow(offset: .zero, blur: 6.8, color: ink.copy(alpha: 0.52))
                glyph(lamp, ink: ink)
            }
        }
        for (i, letter) in ["P", "R", "N", "D", "S"].enumerated() {
            let level = gear(i)
            if level > 0 {
                let ink = color(level == 2 ? 0xff4b31 : 0xe7e7e8)
                local(CGFloat(704 + 48 * i), Telltale.row) {
                    c.setShadow(offset: .zero, blur: 6, color: ink.copy(alpha: level == 2 ? 0.7 : 0.24))
                    text(letter, 0, 0, 32, ink, face: "HelveticaNeue-Medium", stretch: 1.05)
                }
            }
        }
    }
    private func shape(_ points: [(CGFloat, CGFloat)], width: CGFloat = 2.7, fill: Bool = false) {
        c.beginPath()
        for (n, xy) in points.enumerated() {
            let p = CGPoint(x: xy.0, y: xy.1)
            if n == 0 { c.move(to: p) } else { c.addLine(to: p) }
        }
        if fill {
            c.closePath()
            c.fillPath()
        } else {
            c.setLineWidth(width)
            c.strokePath()
        }
    }
    private func curve(_ a: CGPoint, _ p: CGPoint, _ q: CGPoint, _ b: CGPoint, _ width: CGFloat) {
        c.beginPath()
        c.move(to: a)
        c.addCurve(to: b, control1: p, control2: q)
        c.setLineWidth(width)
        c.strokePath()
    }
    private func glyph(_ lamp: Telltale, ink: CGColor) {
        switch lamp {
        case .abs, .brake:
            let brake = lamp == .brake
            local(0, brake ? -6 : 0) {
                let radius: CGFloat = brake ? 10.8 : 17.2
                c.setLineWidth(brake ? 2.5 : 3)
                c.strokeEllipse(in: box(0, 0, radius))
                for shift: CGFloat in [90, 270] {
                    arc(radius + 5.5, shift - 41, shift + 41, 3, ink)
                }
                if brake {
                    shape([(0, -6), (0, 0)], width: 3)
                    c.fillEllipse(in: box(0, 5, 1.7))
                    text("BRAKE", 0, 19, 12.5, ink, face: "HelveticaNeue-Bold")
                } else {
                    text("ABS", 0, 0, 13.8, ink, face: "HelveticaNeue-Bold")
                }
            }
        case .engine:
            shape(
                [
                    (-14, -6), (-8, -6), (-5, -10), (6, -10), (10, -6), (13, -6),
                    (13, -1), (17, -4), (20, -4), (20, 10), (17, 10), (13, 7),
                    (13, 11), (-3, 11), (-9, 6), (-14, 6), (-14, -6),
                ], width: 3.3)
            shape([(-19, -5), (-19, 6)], width: 3)
            shape([(-19, 1), (-14, 1)])
            shape([(-5, -15), (6, -15)], width: 3)
            shape([(0, -15), (0, -10)])
        case .airbag:
            c.fillEllipse(in: box(-7, -5, 8))
            c.fillEllipse(in: box(11, -11, 4.3))
            shape([(11, -3), (7, 8), (-3, 8), (-9, 16)], width: 4.5)
            shape([(13, 6), (16, -2)], width: 3.2)
        case .belt:
            c.fillEllipse(in: box(0, -15, 4.6))
            shape([(-10, 4), (-10, -4), (-8, -9), (-4, -10), (4, -10)], fill: true)
            shape([(9, -7), (11, -3), (10, 6), (5, 4), (-3, 4)], fill: true)
            shape([(-10, 11), (0, 9), (10, 11), (10, 18), (4, 18), (0, 14), (-4, 18), (-10, 18)], fill: true)
            shape([(-14, 11), (14, -14)], width: 2.7)
            curve(CGPoint(x: -14, y: 8), CGPoint(x: -5, y: 5), CGPoint(x: 5, y: 5), CGPoint(x: 14, y: 8), 2.6)
        case .pressure:
            c.beginPath()
            c.move(to: CGPoint(x: -10, y: -13))
            c.addCurve(
                to: CGPoint(x: -11, y: 12), control1: CGPoint(x: -13, y: -7), control2: CGPoint(x: -20, y: 4))
            c.addLine(to: CGPoint(x: 11, y: 12))
            c.addCurve(
                to: CGPoint(x: 10, y: -13), control1: CGPoint(x: 20, y: 4), control2: CGPoint(x: 13, y: -7))
            c.setLineWidth(3.1)
            c.strokePath()
            for x in stride(from: -10, through: 10, by: 5) {
                shape([(CGFloat(x), 12), (CGFloat(x), 15)], width: 2.2)
            }
            shape([(0, -9), (0, 1)], width: 4)
            c.fillEllipse(in: box(0, 6.5, 2.2))
        case .stabilityOff, .stability:
            local(0, lamp == .stabilityOff ? -10 : -5) {
                shape(
                    [
                        (-12, -1), (-9, -8), (-6, -10), (6, -10), (9, -8), (12, -1), (14, 2),
                        (14, 8), (-14, 8), (-14, 2), (-12, -1), (12, -1),
                    ], width: 2.4)
                for x: CGFloat in [-9, 9] {
                    shape([(x, 8), (x, 11)], width: 3)
                    shape([(x - 1.5, 3.5), (x + 1.5, 3.5)], width: 2.2)
                    curve(
                        CGPoint(x: x, y: 14), CGPoint(x: x - 10, y: 18), CGPoint(x: x + 10, y: 19),
                        CGPoint(x: x, y: 24), 2.7)
                }
                if lamp == .stabilityOff { text("OFF", 0, 32, 12, ink, face: "HelveticaNeue-Bold") }
            }
        case .left, .right:
            if lamp == .right { c.scaleBy(x: -1, y: 1) }
            shape([(-18, 0), (0, -16), (0, -7), (17, -7), (17, 7), (0, 7), (0, 16)], fill: true)
        case .high, .fog:
            let fog = lamp == .fog
            if fog { c.scaleBy(x: 0.88, y: 0.88) }
            c.beginPath()
            c.move(to: CGPoint(x: 0, y: -11))
            c.addCurve(
                to: CGPoint(x: 0, y: 11), control1: CGPoint(x: -4, y: -4), control2: CGPoint(x: -4, y: 4))
            c.addCurve(
                to: CGPoint(x: 0, y: -11), control1: CGPoint(x: 24, y: 11), control2: CGPoint(x: 24, y: -11))
            c.closePath()
            c.setLineWidth(2.7)
            c.strokePath()
            if fog {
                for y: CGFloat in [-9, -2, 5] { shape([(-20, y + 7), (-7, y)], width: 2.4) }
                curve(
                    CGPoint(x: -14, y: -11), CGPoint(x: -5, y: -4), CGPoint(x: -21, y: 4),
                    CGPoint(x: -12, y: 14), 2.4)
            } else {
                for y: CGFloat in [-9, -3, 3, 9] { shape([(-19, y), (-7, y)], width: 2.5) }
            }
        case .parking:
            for direction: CGFloat in [-1, 1] {
                local {
                    c.scaleBy(x: direction, y: 1)
                    shape([(11, -8), (11, 8)])
                    curve(
                        CGPoint(x: 11, y: -8), CGPoint(x: 0, y: -8), CGPoint(x: 0, y: 8),
                        CGPoint(x: 11, y: 8), 2.6)
                    for y: CGFloat in [-1, 0, 1] { shape([(16, y * 6), (21, y * 10)], width: 2.2) }
                }
            }
        }
    }

    func smallGaugeMark(fuel: Bool, ink: CGColor) {
        local(fuel ? -65 : 65, 19) {
            c.setLineCap(.round)
            c.setLineJoin(.round)
            c.setStrokeColor(ink)
            c.setFillColor(ink)
            if fuel {
                shape([(-16, -4), (-22, 2), (-16, 8)], fill: true)
                shape([(-10, 12), (-10, -11), (3, -11), (3, 12)], width: 2.3)
                shape([(-11, 12), (4, 12)], width: 2.8)
                c.fill(CGRect(x: -8, y: -9, width: 9, height: 8))
                shape([(4, 1), (7, 1), (7, 9), (10, 11), (13, 9), (13, -4), (8, -10)], width: 2.2)
                shape([(10, -7), (10, -4), (13, -1)], width: 2.1)
            } else {
                shape([(-3, -14), (-3, 0)], width: 3)
                c.fillEllipse(in: box(-3, 1, 3.8))
                for y: CGFloat in [-12, -8, -4] { shape([(-2, y), (5, y)], width: 2.4) }
                for y: CGFloat in [7, 12] {
                    shape(
                        [(-14, y), (-10, y + 1), (-5, y - 1), (0, y + 1), (5, y - 1), (10, y + 1), (14, y)],
                        width: 1.9)
                }
            }
        }
    }
}
