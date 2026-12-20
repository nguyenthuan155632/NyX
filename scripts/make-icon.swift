#!/usr/bin/env swift
// Draws the NyX app icon and writes assets/NyX.iconset, assets/icon-1024.png
// and assets/NyX.icns (via iconutil).
//
// Usage: swift scripts/make-icon.swift   (run from the project root)

import AppKit
import CoreGraphics

let canvas = 1024
// Apple's macOS icon grid: 824px body centred on a 1024px canvas.
let body: CGFloat = 824
let inset: CGFloat = (1024 - body) / 2
// The artwork is authored on a 1024-unit grid that fills the body.
let grid: CGFloat = 1024
let unit = body / grid

let umbra: UInt32 = 0x08080D
let corona: UInt32 = 0xF9D9A6
let ember: UInt32 = 0xF4B860
let bone: UInt32 = 0xF7F3EC

func rgb(_ hex: UInt32, _ alpha: CGFloat = 1) -> CGColor {
    CGColor(srgbRed: CGFloat((hex >> 16) & 0xFF) / 255,
            green: CGFloat((hex >> 8) & 0xFF) / 255,
            blue: CGFloat(hex & 0xFF) / 255,
            alpha: alpha)
}

func circle(_ x: CGFloat, _ y: CGFloat, _ r: CGFloat) -> CGRect {
    CGRect(x: x - r, y: y - r, width: 2 * r, height: 2 * r)
}

func drawIcon(_ ctx: CGContext) {
    // Flip to a top-left origin and map the artwork grid onto the body.
    ctx.translateBy(x: 0, y: CGFloat(canvas))
    ctx.scaleBy(x: 1, y: -1)
    ctx.translateBy(x: inset, y: inset)
    ctx.scaleBy(x: unit, y: unit)

    let rect = CGRect(x: 0, y: 0, width: grid, height: grid)
    let shape = CGPath(roundedRect: rect, cornerWidth: 230, cornerHeight: 230, transform: nil)

    // Soft drop shadow under the body. Shadow offsets ignore the CTM and are
    // in device pixels with a bottom-left origin, so negative y is downward.
    ctx.saveGState()
    ctx.setShadow(offset: CGSize(width: 0, height: -12), blur: 28, color: rgb(0x000000, 0.5))
    ctx.addPath(shape)
    ctx.setFillColor(rgb(umbra))
    ctx.fillPath()
    ctx.restoreGState()

    ctx.saveGState()
    ctx.addPath(shape)
    ctx.clip()

    // Ember glow: a blurred ring around the disc. The ring itself is drawn one
    // canvas to the left, outside the clip, so only its shadow lands here. The
    // shadow blur is twice the Gaussian's standard deviation (26 grid units).
    let disc = circle(512, 512, 300)
    ctx.saveGState()
    ctx.setShadow(offset: CGSize(width: CGFloat(canvas), height: 0), blur: 2 * 26 * unit,
                  color: rgb(ember, 0.75))
    ctx.setStrokeColor(rgb(ember))
    ctx.setLineWidth(40)
    ctx.strokeEllipse(in: disc.offsetBy(dx: -CGFloat(canvas) / unit, dy: 0))
    ctx.restoreGState()

    // Eclipsed disc with its corona.
    ctx.setFillColor(rgb(umbra))
    ctx.fillEllipse(in: disc)
    ctx.setStrokeColor(rgb(corona))
    ctx.setLineWidth(18)
    ctx.strokeEllipse(in: disc)

    // Prompt chevron.
    ctx.addLines(between: [CGPoint(x: 392, y: 432), CGPoint(x: 480, y: 512), CGPoint(x: 392, y: 592)])
    ctx.setStrokeColor(rgb(bone))
    ctx.setLineWidth(52)
    ctx.setLineCap(.round)
    ctx.setLineJoin(.round)
    ctx.strokePath()

    // Cursor.
    ctx.addPath(CGPath(roundedRect: CGRect(x: 526, y: 560, width: 128, height: 44),
                       cornerWidth: 22, cornerHeight: 22, transform: nil))
    ctx.setFillColor(rgb(ember))
    ctx.fillPath()
    ctx.restoreGState()

    // Hairline rim.
    ctx.addPath(CGPath(roundedRect: rect.insetBy(dx: 6, dy: 6),
                       cornerWidth: 224, cornerHeight: 224, transform: nil))
    ctx.setStrokeColor(rgb(0xFFFFFF, 0.07))
    ctx.setLineWidth(12)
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
let iconset = assets.appendingPathComponent("NyX.iconset")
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
iconutil.arguments = ["-c", "icns", iconset.path, "-o", assets.appendingPathComponent("NyX.icns").path]
try! iconutil.run()
iconutil.waitUntilExit()
guard iconutil.terminationStatus == 0 else { fatalError("iconutil failed") }
print("wrote assets/icon-1024.png, assets/NyX.iconset, assets/NyX.icns")
