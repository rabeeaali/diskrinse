// Draws the DiskRinse app icon: the orb from the app — a glass sphere of water
// with a band of coral silt on top. Run through scripts/make-icon.sh, which
// turns the PNG into .icns.
//
//   swift scripts/make-icon.swift <out.png>

import AppKit

let side = 1024
let out = CommandLine.arguments.dropFirst().first ?? "icon.png"

func rgb(_ hex: UInt32, _ alpha: CGFloat = 1) -> CGColor {
    CGColor(
        red: CGFloat((hex >> 16) & 0xff) / 255,
        green: CGFloat((hex >> 8) & 0xff) / 255,
        blue: CGFloat(hex & 0xff) / 255,
        alpha: alpha)
}

let rep = NSBitmapImageRep(
    bitmapDataPlanes: nil, pixelsWide: side, pixelsHigh: side,
    bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
    colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
let g = NSGraphicsContext(bitmapImageRep: rep)!.cgContext
let space = CGColorSpaceCreateDeviceRGB()

func gradient(_ stops: [(UInt32, CGFloat, CGFloat)]) -> CGGradient {
    CGGradient(
        colorsSpace: space,
        colors: stops.map { rgb($0.0, $0.2) } as CFArray,
        locations: stops.map { $0.1 })!
}

/// A soft round light.
func glow(_ hex: UInt32, _ alpha: CGFloat, at centre: CGPoint, radius: CGFloat) {
    g.drawRadialGradient(
        gradient([(hex, 0, alpha), (hex, 1, 0)]),
        startCenter: centre, startRadius: 0, endCenter: centre, endRadius: radius, options: [])
}

// Plate: the standard macOS icon shape, 824pt inside a 1024pt canvas.
let plate = CGRect(x: 100, y: 100, width: 824, height: 824)
let plateShape = CGPath(roundedRect: plate, cornerWidth: 186, cornerHeight: 186, transform: nil)
g.saveGState()
g.addPath(plateShape)
g.clip()
g.drawLinearGradient(
    gradient([(0x124262, 0, 1), (0x071a2b, 0.55, 1), (0x040b14, 1, 1)]),
    start: CGPoint(x: 300, y: 924), end: CGPoint(x: 724, y: 100), options: [.drawsBeforeStartLocation, .drawsAfterEndLocation])
// The same two lights that drift behind the app's window.
glow(0x2ee6c5, 0.34, at: CGPoint(x: 860, y: 900), radius: 560)
glow(0x266eff, 0.42, at: CGPoint(x: 160, y: 140), radius: 560)
// Light pooled under the sphere.
glow(0x45c0fb, 0.5, at: CGPoint(x: 512, y: 400), radius: 400)
g.restoreGState()

g.addPath(CGPath(
    roundedRect: plate.insetBy(dx: 3, dy: 3), cornerWidth: 183, cornerHeight: 183, transform: nil))
g.setStrokeColor(rgb(0xffffff, 0.12))
g.setLineWidth(6)
g.strokePath()

// Sphere.
let centre = CGPoint(x: 512, y: 512)
let radius: CGFloat = 296
let sphere = CGRect(x: centre.x - radius, y: centre.y - radius, width: radius * 2, height: radius * 2)

/// Everything below a wave whose middle sits at height `y`.
func water(_ y: CGFloat, swell: CGFloat) -> CGPath {
    let path = CGMutablePath()
    path.move(to: CGPoint(x: sphere.minX - 4, y: y + swell * 0.4))
    path.addCurve(
        to: CGPoint(x: centre.x, y: y),
        control1: CGPoint(x: sphere.minX + 150, y: y + swell * 1.5),
        control2: CGPoint(x: centre.x - 140, y: y + swell * 0.9))
    path.addCurve(
        to: CGPoint(x: sphere.maxX + 4, y: y - swell * 0.2),
        control1: CGPoint(x: centre.x + 140, y: y - swell * 0.9),
        control2: CGPoint(x: sphere.maxX - 150, y: y - swell * 1.3))
    path.addLine(to: CGPoint(x: sphere.maxX + 4, y: sphere.minY - 4))
    path.addLine(to: CGPoint(x: sphere.minX - 4, y: sphere.minY - 4))
    path.closeSubpath()
    return path
}

g.saveGState()
g.addEllipse(in: sphere)
g.clip()

// Empty glass.
g.drawRadialGradient(
    gradient([(0xbee4ff, 0, 0.3), (0x4682b4, 0.55, 0.16), (0x04101e, 1, 0.6)]),
    startCenter: CGPoint(x: centre.x - 100, y: centre.y + 140), startRadius: 16,
    endCenter: centre, endRadius: radius * 1.05, options: [])

let siltTop: CGFloat = 640
let waterTop: CGFloat = 556

// The far side of the surface.
g.addPath(water(siltTop + 14, swell: -22))
g.setFillColor(rgb(0xffc4a3, 0.92))
g.fillPath()

// Silt: what a clean removes.
g.saveGState()
g.addPath(water(siltTop, swell: 26))
g.clip()
g.drawLinearGradient(
    gradient([(0xffab73, 0, 1), (0xff4d73, 1, 1)]),
    start: CGPoint(x: 512, y: siltTop + 40), end: CGPoint(x: 512, y: waterTop - 30), options: [.drawsBeforeStartLocation, .drawsAfterEndLocation])
g.restoreGState()

// Water: what stays.
g.saveGState()
g.addPath(water(waterTop, swell: 18))
g.clip()
g.drawLinearGradient(
    gradient([(0x66d4ff, 0, 1), (0x1877dd, 0.5, 1), (0x0a3d96, 1, 1)]),
    start: CGPoint(x: 512, y: waterTop + 30), end: CGPoint(x: 512, y: sphere.minY), options: [.drawsBeforeStartLocation, .drawsAfterEndLocation])
g.restoreGState()

// Light coming up through the water.
g.setBlendMode(.plusLighter)
glow(0x5adcff, 0.34, at: CGPoint(x: 512, y: sphere.minY + 16), radius: radius)
g.setBlendMode(.normal)

// Bubbles.
for (x, y, r) in [(420.0, 470.0, 13.0), (596.0, 392.0, 9.0), (468.0, 338.0, 7.0), (640.0, 500.0, 6.0)] {
    let bubble = CGRect(x: x - r, y: y - r, width: r * 2, height: r * 2)
    g.setFillColor(rgb(0xffffff, 0.12))
    g.fillEllipse(in: bubble)
    g.setStrokeColor(rgb(0xffffff, 0.5))
    g.setLineWidth(3)
    g.strokeEllipse(in: bubble)
}

// The sphere turns away at its edge.
g.drawRadialGradient(
    gradient([(0x020a16, 0, 0), (0x020a16, 1, 0.5)]),
    startCenter: centre, startRadius: radius * 0.55, endCenter: centre, endRadius: radius, options: [])

// The window reflected in the glass.
g.saveGState()
g.translateBy(x: centre.x - 108, y: centre.y + 154)
g.rotate(by: 0.62)
g.scaleBy(x: 1, y: 0.48)
glow(0xffffff, 0.55, at: .zero, radius: 140)
g.restoreGState()
g.restoreGState()

// Rim: bright where the light lands, faint opposite it.
g.saveGState()
g.addEllipse(in: sphere.insetBy(dx: 3, dy: 3))
g.setLineWidth(7)
g.replacePathWithStrokedPath()
g.clip()
g.drawLinearGradient(
    gradient([(0xffffff, 0, 0.8), (0xffffff, 0.5, 0.16), (0xffffff, 1, 0.38)]),
    start: CGPoint(x: sphere.minX, y: sphere.maxY), end: CGPoint(x: sphere.maxX, y: sphere.minY), options: [.drawsBeforeStartLocation, .drawsAfterEndLocation])
g.restoreGState()

g.setLineCap(.round)
g.setLineWidth(11)
g.setStrokeColor(rgb(0xffffff, 0.45))
g.addArc(center: centre, radius: radius * 0.88, startAngle: 2.2, endAngle: 2.74, clockwise: false)
g.strokePath()

let png = rep.representation(using: .png, properties: [:])!
try! png.write(to: URL(fileURLWithPath: out))
