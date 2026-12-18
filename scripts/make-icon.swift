#!/usr/bin/env swift
// Draws the Nyx app icon and writes assets/Nyx.iconset, assets/icon-1024.png
// and assets/Nyx.icns (via iconutil).
//
// Usage: swift scripts/make-icon.swift   (run from the project root)

import AppKit
import CoreGraphics

let canvas = 1024
// Apple's macOS icon grid: 824px body centred on a 1024px canvas.
let body: CGFloat = 824
let inset: CGFloat = (1024 - body) / 2
// The artwork is authored on a 160-unit grid (same as the design file).
let unit = body / 160

func rgb(_ hex: UInt32, _ alpha: CGFloat = 1) -> CGColor {
    CGColor(srgbRed: CGFloat((hex >> 16) & 0xFF) / 255,
            green: CGFloat((hex >> 8) & 0xFF) / 255,
            blue: CGFloat(hex & 0xFF) / 255,
            alpha: alpha)
}

func drawIcon(_ ctx: CGContext) {
    let space = CGColorSpace(name: CGColorSpace.sRGB)!

    // Flip to a top-left origin and map the 160-unit grid onto the body.
    ctx.translateBy(x: 0, y: CGFloat(canvas))
    ctx.scaleBy(x: 1, y: -1)
    ctx.translateBy(x: inset, y: inset)
    ctx.scaleBy(x: unit, y: unit)

    let rect = CGRect(x: 0, y: 0, width: 160, height: 160)
    let shape = CGPath(roundedRect: rect, cornerWidth: 37, cornerHeight: 37, transform: nil)

    // Soft drop shadow under the body. Shadow offsets ignore the CTM and are
    // in device pixels with a bottom-left origin, so negative y is downward.
    ctx.saveGState()
    ctx.setShadow(offset: CGSize(width: 0, height: -12), blur: 28, color: rgb(0x000000, 0.5))
    ctx.addPath(shape)
    ctx.setFillColor(rgb(0x0A0E1F))
    ctx.fillPath()
    ctx.restoreGState()

    ctx.saveGState()
    ctx.addPath(shape)
    ctx.clip()

    // Diagonal field gradient.
    let field = CGGradient(colorsSpace: space,
                           colors: [rgb(0x2B3684), rgb(0x141A3C), rgb(0x0A0E1F)] as CFArray,
                           locations: [0, 0.55, 1])!
    ctx.drawLinearGradient(field, start: .zero, end: CGPoint(x: 160, y: 160), options: [])

    // Mint glow from the top-left.
    let glow = CGGradient(colorsSpace: space,
                          colors: [rgb(0x6FE3B6, 0.38), rgb(0x6FE3B6, 0)] as CFArray,
                          locations: [0, 1])!
    let glowCenter = CGPoint(x: 0.22 * 160, y: 0.14 * 160)
    ctx.drawRadialGradient(glow, startCenter: glowCenter, startRadius: 0,
                           endCenter: glowCenter, endRadius: 0.7 * 160, options: [])

    // "N": three translucent strokes; where they overlap the white doubles up.
    let strokes: [[CGPoint]] = [
        [CGPoint(x: 42, y: 34), CGPoint(x: 64, y: 34), CGPoint(x: 64, y: 120), CGPoint(x: 42, y: 120)],
        [CGPoint(x: 96, y: 34), CGPoint(x: 118, y: 34), CGPoint(x: 118, y: 120), CGPoint(x: 96, y: 120)],
        [CGPoint(x: 42, y: 34), CGPoint(x: 64, y: 34), CGPoint(x: 118, y: 120), CGPoint(x: 96, y: 120)],
    ]
    ctx.setFillColor(rgb(0xFFFFFF, 0.36))
    for s in strokes {
        ctx.addLines(between: s)
        ctx.closePath()
        ctx.fillPath()
    }

    // Mint prompt pill.
    let pill = CGPath(roundedRect: CGRect(x: 69, y: 130, width: 22, height: 9),
                      cornerWidth: 3.5, cornerHeight: 3.5, transform: nil)
    ctx.addPath(pill)
    ctx.setFillColor(rgb(0x6FE3B6))
    ctx.fillPath()
    ctx.restoreGState()

    // Hairline rim.
    let rim = CGPath(roundedRect: rect.insetBy(dx: 0.75, dy: 0.75),
                     cornerWidth: 36.25, cornerHeight: 36.25, transform: nil)
    ctx.addPath(rim)
    ctx.setStrokeColor(rgb(0xFFFFFF, 0.16))
    ctx.setLineWidth(1.5)
    ctx.strokePath()
}

func render() -> CGImage {
    let ctx = CGContext(data: nil, width: canvas, height: canvas, bitsPerComponent: 8,
                        bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!,
                        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    ctx.interpolationQuality = .high
    drawIcon(ctx)
    return ctx.makeImage()!
}

func resized(_ image: CGImage, to px: Int) -> CGImage {
    let ctx = CGContext(data: nil, width: px, height: px, bitsPerComponent: 8,
                        bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!,
                        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    ctx.interpolationQuality = .high
    ctx.draw(image, in: CGRect(x: 0, y: 0, width: px, height: px))
    return ctx.makeImage()!
}

func writePNG(_ image: CGImage, to url: URL) {
    let rep = NSBitmapImageRep(cgImage: image)
    guard let data = rep.representation(using: .png, properties: [:]) else {
        fatalError("could not encode \(url.path)")
    }
    try! data.write(to: url)
}

let fm = FileManager.default
let assets = URL(fileURLWithPath: fm.currentDirectoryPath).appendingPathComponent("assets")
let iconset = assets.appendingPathComponent("Nyx.iconset")
try? fm.removeItem(at: iconset)
try! fm.createDirectory(at: iconset, withIntermediateDirectories: true)

let master = render()
writePNG(master, to: assets.appendingPathComponent("icon-1024.png"))

for size in [16, 32, 128, 256, 512] {
    writePNG(resized(master, to: size), to: iconset.appendingPathComponent("icon_\(size)x\(size).png"))
    writePNG(resized(master, to: size * 2), to: iconset.appendingPathComponent("icon_\(size)x\(size)@2x.png"))
}

let iconutil = Process()
iconutil.executableURL = URL(fileURLWithPath: "/usr/bin/iconutil")
iconutil.arguments = ["-c", "icns", iconset.path, "-o", assets.appendingPathComponent("Nyx.icns").path]
try! iconutil.run()
iconutil.waitUntilExit()
guard iconutil.terminationStatus == 0 else { fatalError("iconutil failed") }
print("wrote assets/icon-1024.png, assets/Nyx.iconset, assets/Nyx.icns")
