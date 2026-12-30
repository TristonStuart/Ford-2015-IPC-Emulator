import CoreGraphics
// Build the locally drawn app icon without any asset downloads.
import Foundation
import ImageIO

func rgb(_ n: Int) -> CGColor {
    CGColor(
        srgbRed: CGFloat((n >> 16) & 255) / 255, green: CGFloat((n >> 8) & 255) / 255,
        blue: CGFloat(n & 255) / 255, alpha: 1)
}
func icon(_ size: Int) -> CGImage {
    let space = CGColorSpace(name: CGColorSpace.sRGB)!
    let c = CGContext(
        data: nil, width: size, height: size, bitsPerComponent: 8, bytesPerRow: 0, space: space,
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    let scale = CGFloat(size) / 1024
    c.scaleBy(x: scale, y: scale)
    let border = CGPath(
        roundedRect: CGRect(x: 56, y: 56, width: 912, height: 912), cornerWidth: 202, cornerHeight: 202,
        transform: nil)
    c.addPath(border)
    c.clip()
    let grad = CGGradient(
        colorsSpace: space, colors: [rgb(0x080b10), rgb(0x242b34), rgb(0x454f5e)] as CFArray, locations: nil)!
    c.drawLinearGradient(grad, start: CGPoint(x: 512, y: 56), end: CGPoint(x: 512, y: 968), options: [])
    c.translateBy(x: 512, y: 494)
    c.setStrokeColor(rgb(0xaeb8c1))
    c.setLineWidth(22)
    c.strokeEllipse(in: CGRect(x: -379, y: -379, width: 758, height: 758))
    c.setFillColor(rgb(0x10151d))
    c.fillEllipse(in: CGRect(x: -352, y: -352, width: 704, height: 704))
    for i in 0...24 {
        c.saveGState()
        c.rotate(by: CGFloat(120 - i * 10) * CGFloat.pi / 180)
        c.setFillColor(rgb(i >= 20 ? 0xe7443f : 0xeff7ff))
        let w: CGFloat = i % 3 == 0 ? 25 : 9
        let h: CGFloat = i % 3 == 0 ? 90 : 43
        c.fill(CGRect(x: -w / 2, y: 325 - h, width: w, height: h))
        c.restoreGState()
    }
    c.rotate(by: -CGFloat.pi * 0.23)
    c.setFillColor(rgb(0xfe4329))
    c.beginPath()
    c.move(to: CGPoint(x: -42, y: -114))
    c.addLine(to: CGPoint(x: 42, y: -114))
    c.addLine(to: CGPoint(x: 8, y: 299))
    c.addLine(to: CGPoint(x: -8, y: 299))
    c.closePath()
    c.fillPath()
    c.setFillColor(rgb(0xdde4ef))
    c.fillEllipse(in: CGRect(x: -68, y: -68, width: 136, height: 136))
    c.setFillColor(rgb(0x232832))
    c.fillEllipse(in: CGRect(x: -51, y: -51, width: 102, height: 102))
    return c.makeImage()!
}
// Write the ten standard and Retina representations together. Specifying
// density distinguishes e.g. 32 points at 2x from 64 points at 1x.
let file = URL(fileURLWithPath: CommandLine.arguments[1])
let sizes = [16, 32, 128, 256, 512]
let count = sizes.count * 2
guard let dest = CGImageDestinationCreateWithURL(
    file as CFURL, "com.apple.icns" as CFString, count, nil)
else {
    fputs("ImageIO could not create the application icon.\n", stderr)
    exit(1)
}
for size in sizes {
    for scale in [1, 2] {
        let density = [kCGImagePropertyDPIWidth: 72 * scale, kCGImagePropertyDPIHeight: 72 * scale]
        CGImageDestinationAddImage(dest, icon(size * scale), density as CFDictionary)
    }
}
guard CGImageDestinationFinalize(dest),
    let source = CGImageSourceCreateWithURL(file as CFURL, nil),
    CGImageSourceGetCount(source) == count
else {
    fputs("ImageIO could not verify the ten application icon sizes.\n", stderr)
    exit(1)
}
