// Draws the picture behind the installer window: DiskRinse's water, an arrow
// from where the app sits to where the Applications shortcut sits, and one
// line saying what to do. Run through scripts/make-dmg.sh.
//
//   swift scripts/make-dmg-background.swift <out-dir>
//
// Writes background.png and background@2x.png. The icon positions here must
// match scripts/dmg-settings.py.

import AppKit

let width: CGFloat = 660
// The window shows 400pt of this; the rest is spare in case its title bar is
// shorter than expected.
let height: CGFloat = 420
let appCentre = CGPoint(x: 175, y: 190)
let folderCentre = CGPoint(x: 485, y: 190)

let outDir = CommandLine.arguments.dropFirst().first ?? "."
let space = CGColorSpaceCreateDeviceRGB()

func rgb(_ hex: UInt32, _ alpha: CGFloat = 1) -> CGColor {
    // sRGB, so the tones written here are the tones in the file.
    CGColor(
        srgbRed: CGFloat((hex >> 16) & 0xff) / 255,
        green: CGFloat((hex >> 8) & 0xff) / 255,
        blue: CGFloat(hex & 0xff) / 255,
        alpha: alpha)
}

func gradient(_ stops: [(UInt32, CGFloat, CGFloat)]) -> CGGradient {
    CGGradient(
        colorsSpace: space,
        colors: stops.map { rgb($0.0, $0.2) } as CFArray,
        locations: stops.map { $0.1 })!
}

let everywhere: CGGradientDrawingOptions = [.drawsBeforeStartLocation, .drawsAfterEndLocation]

func draw(scale: CGFloat, to name: String) {
    let rep = NSBitmapImageRep(
        bitmapDataPlanes: nil, pixelsWide: Int(width * scale), pixelsHigh: Int(height * scale),
        bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
        colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
    let g = NSGraphicsContext(bitmapImageRep: rep)!.cgContext
    // Work in points from the top-left corner, as Finder places the icons.
    g.scaleBy(x: scale, y: scale)
    g.translateBy(x: 0, y: height)
    g.scaleBy(x: 1, y: -1)
    NSGraphicsContext.current = NSGraphicsContext(cgContext: g, flipped: true)

    func glow(_ hex: UInt32, _ alpha: CGFloat, at centre: CGPoint, radius: CGFloat) {
        g.drawRadialGradient(
            gradient([(hex, 0, alpha), (hex, 1, 0)]),
            startCenter: centre, startRadius: 0, endCenter: centre, endRadius: radius, options: [])
    }

    // Water. Finder writes the icon names in black or in white depending on
    // the Mac's appearance, so the tone behind them is kept in the middle,
    // where both can be read.
    g.drawLinearGradient(
        gradient([(0x287bb4, 0, 1), (0x1c8487, 1, 1)]),
        start: CGPoint(x: 0, y: 0), end: CGPoint(x: width, y: height), options: everywhere)
    // Light from the surface, depth below.
    g.drawLinearGradient(
        gradient([(0xffffff, 0, 0.12), (0xffffff, 0.4, 0), (0x031523, 1, 0.22)]),
        start: CGPoint(x: 0, y: 0), end: CGPoint(x: 0, y: height), options: everywhere)
    glow(0x7df5e3, 0.12, at: CGPoint(x: width - 40, y: -20), radius: 300)

    // Swells along the bottom.
    func swell(top: CGFloat, rise: CGFloat, alpha: CGFloat) {
        let path = CGMutablePath()
        path.move(to: CGPoint(x: -10, y: top + rise * 0.3))
        path.addCurve(
            to: CGPoint(x: width / 2, y: top),
            control1: CGPoint(x: width * 0.18, y: top - rise),
            control2: CGPoint(x: width * 0.32, y: top + rise))
        path.addCurve(
            to: CGPoint(x: width + 10, y: top - rise * 0.2),
            control1: CGPoint(x: width * 0.68, y: top - rise),
            control2: CGPoint(x: width * 0.84, y: top + rise))
        path.addLine(to: CGPoint(x: width + 10, y: height + 10))
        path.addLine(to: CGPoint(x: -10, y: height + 10))
        path.closeSubpath()
        g.addPath(path)
        g.setFillColor(rgb(0xffffff, alpha))
        g.fillPath()
    }
    swell(top: 318, rise: 16, alpha: 0.055)
    swell(top: 346, rise: -14, alpha: 0.05)

    // Light pooled where each icon rests.
    glow(0xffffff, 0.12, at: appCentre, radius: 96)
    glow(0xffffff, 0.12, at: folderCentre, radius: 96)

    // The arrow.
    let y = appCentre.y
    let arrow = CGMutablePath()
    arrow.move(to: CGPoint(x: 281, y: y))
    arrow.addLine(to: CGPoint(x: 376, y: y))
    arrow.move(to: CGPoint(x: 354, y: y - 22))
    arrow.addLine(to: CGPoint(x: 378, y: y))
    arrow.addLine(to: CGPoint(x: 354, y: y + 22))
    g.saveGState()
    g.setShadow(offset: CGSize(width: 0, height: -2 * scale), blur: 8 * scale, color: rgb(0x031523, 0.28))
    g.addPath(arrow)
    g.setStrokeColor(rgb(0xffffff, 0.96))
    g.setLineWidth(9)
    g.setLineCap(.round)
    g.setLineJoin(.round)
    g.strokePath()
    g.restoreGState()

    // Words.
    func rounded(_ size: CGFloat, _ weight: NSFont.Weight) -> NSFont {
        let base = NSFont.systemFont(ofSize: size, weight: weight)
        guard let descriptor = base.fontDescriptor.withDesign(.rounded) else { return base }
        return NSFont(descriptor: descriptor, size: size) ?? base
    }
    func line(_ text: String, font: NSFont, alpha: CGFloat, top: CGFloat) {
        let shadow = NSShadow()
        shadow.shadowColor = NSColor(cgColor: rgb(0x031523, 0.3))
        shadow.shadowBlurRadius = 6
        shadow.shadowOffset = NSSize(width: 0, height: -1)
        let string = NSAttributedString(string: text, attributes: [
            .font: font,
            .foregroundColor: NSColor(white: 1, alpha: alpha),
            .shadow: shadow,
        ])
        let size = string.size()
        string.draw(at: NSPoint(x: (width - size.width) / 2, y: top))
    }
    line("Drag DiskRinse to Applications", font: rounded(21, .semibold), alpha: 1, top: 40)
    line("Then open it from Spotlight or your Applications folder", font: rounded(12.5, .medium), alpha: 0.82, top: 322)

    // Sized in points, so the @2x file is written as 144 dpi.
    rep.size = NSSize(width: width, height: height)
    let png = rep.representation(using: .png, properties: [:])!
    try! png.write(to: URL(fileURLWithPath: outDir).appendingPathComponent(name))
}

draw(scale: 1, to: "background.png")
draw(scale: 2, to: "background@2x.png")
