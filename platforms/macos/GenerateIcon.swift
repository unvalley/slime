import AppKit

guard CommandLine.arguments.count == 4 else {
    fatalError("usage: GenerateIcon.swift ASSETS MENU_TIFF APP_ICONSET")
}

let assets = URL(fileURLWithPath: CommandLine.arguments[1])
let menuURL = URL(fileURLWithPath: CommandLine.arguments[2])
let iconset = URL(fileURLWithPath: CommandLine.arguments[3])
guard let mark = NSImage(contentsOf: assets.appendingPathComponent("mark.svg")),
      let mascot = NSImage(contentsOf: assets.appendingPathComponent("mascot.png")) else {
    fatalError("failed to load Slime artwork")
}

func render(pixels: Int, points: Int, draw: (CGContext) -> Void) -> NSBitmapImageRep {
    guard let bitmap = NSBitmapImageRep(
        bitmapDataPlanes: nil, pixelsWide: pixels, pixelsHigh: pixels, bitsPerSample: 8,
        samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB,
        bytesPerRow: 0, bitsPerPixel: 0
    ), let graphics = NSGraphicsContext(bitmapImageRep: bitmap) else {
        fatalError("failed to allocate icon bitmap")
    }
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = graphics
    graphics.imageInterpolation = .high
    let scale = CGFloat(pixels) / 1024
    graphics.cgContext.scaleBy(x: scale, y: scale)
    draw(graphics.cgContext)
    NSGraphicsContext.restoreGraphicsState()
    bitmap.size = NSSize(width: points, height: points)
    return bitmap
}

// A flat, high-contrast mark keeps both eyes and the dakuten visible at 16pt.
let canvas = CGRect(x: 0, y: 0, width: 1024, height: 1024)
let menu = NSImage(size: NSSize(width: 16, height: 16))
for scale in [1, 2] {
    menu.addRepresentation(render(pixels: 16 * scale, points: 16) { _ in
        mark.draw(in: canvas)
    })
}
guard let tiff = menu.tiffRepresentation else { fatalError("failed to encode menu icon") }
try tiff.write(to: menuURL, options: .atomic)

func drawAppIcon(_ context: CGContext) {
    let tile = NSBezierPath()
    tile.move(to: NSPoint(x: 512, y: 100))
    // Rotate the path after each corner so the next one starts at the same midpoint.
    for _ in 0..<4 {
        tile.line(to: NSPoint(x: 664, y: 100))
        tile.curve(to: NSPoint(x: 924, y: 360), controlPoint1: NSPoint(x: 856, y: 100),
                   controlPoint2: NSPoint(x: 924, y: 168))
        tile.line(to: NSPoint(x: 924, y: 512))
        var turn = AffineTransform()
        turn.translate(x: 512, y: 512)
        turn.rotate(byDegrees: -90)
        turn.translate(x: -512, y: -512)
        tile.transform(using: turn)
    }
    tile.close()
    context.saveGState()
    context.setShadow(offset: CGSize(width: 0, height: -18), blur: 30,
                      color: NSColor.black.withAlphaComponent(0.32).cgColor)
    NSColor.black.setFill()
    tile.fill()
    context.restoreGState()

    let top = NSColor(srgbRed: 0.19, green: 0.20, blue: 0.18, alpha: 1)
    let bottom = NSColor(srgbRed: 0.045, green: 0.05, blue: 0.04, alpha: 1)
    NSGradient(starting: top, ending: bottom)?.draw(in: tile, angle: -90)
    NSColor.white.withAlphaComponent(0.16).setStroke()
    tile.lineWidth = 3
    tile.stroke()
    tile.addClip()

    // Reflected light beneath the jelly.
    context.saveGState()
    context.translateBy(x: 512, y: 270)
    context.scaleBy(x: 1, y: 0.27)
    let lime = NSColor(srgbRed: 0.68, green: 1, blue: 0.09, alpha: 0.42)
    NSGradient(starting: lime, ending: lime.withAlphaComponent(0))?.draw(
        fromCenter: .zero, radius: 0, toCenter: .zero, radius: 390, options: []
    )
    context.restoreGState()
    mascot.draw(in: CGRect(x: 157, y: 150, width: 710, height: 710))
}

try FileManager.default.createDirectory(at: iconset, withIntermediateDirectories: true)
for points in [16, 32, 128, 256, 512] {
    for scale in [1, 2] {
        let suffix = scale == 2 ? "@2x" : ""
        let url = iconset.appendingPathComponent("icon_\(points)x\(points)\(suffix).png")
        let bitmap = render(pixels: points * scale, points: points, draw: drawAppIcon)
        guard let png = bitmap.representation(using: .png, properties: [:]) else {
            fatalError("failed to encode \(url.lastPathComponent)")
        }
        try png.write(to: url, options: .atomic)
    }
}
