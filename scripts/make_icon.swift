import AppKit
import Foundation

let size: CGFloat = 1024
let outPath = CommandLine.arguments.count > 1 ? CommandLine.arguments[1] : "AppIcon.png"

let rep = NSBitmapImageRep(
    bitmapDataPlanes: nil,
    pixelsWide: Int(size),
    pixelsHigh: Int(size),
    bitsPerSample: 8,
    samplesPerPixel: 4,
    hasAlpha: true,
    isPlanar: false,
    colorSpaceName: .deviceRGB,
    bytesPerRow: 0,
    bitsPerPixel: 0
)!

NSGraphicsContext.saveGraphicsState()
NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)

// Clear transparent canvas
NSColor.clear.setFill()
NSRect(x: 0, y: 0, width: size, height: size).fill()

// macOS standard icon inset & rounded squircle
let inset: CGFloat = 92
let cardRect = NSRect(x: inset, y: inset, width: size - inset * 2, height: size - inset * 2)
let radius: CGFloat = 190
let path = NSBezierPath(roundedRect: cardRect, xRadius: radius, yRadius: radius)

// Deep slate gradient background matching Gardener theme (#0e1116 -> #161d28)
let bgGrad = NSGradient(
    starting: NSColor(calibratedRed: 0.086, green: 0.114, blue: 0.157, alpha: 1.0),
    ending: NSColor(calibratedRed: 0.055, green: 0.067, blue: 0.086, alpha: 1.0)
)!
bgGrad.draw(in: path, angle: -90)

// Subtle emerald top glow clipped to card
NSGraphicsContext.saveGraphicsState()
path.addClip()
let glowGrad = NSGradient(
    starting: NSColor(calibratedRed: 0.063, green: 0.725, blue: 0.506, alpha: 0.24),
    ending: NSColor(calibratedRed: 0.063, green: 0.725, blue: 0.506, alpha: 0.0)
)!
glowGrad.draw(fromCenter: NSPoint(x: size / 2, y: size * 0.78), radius: 20,
              toCenter: NSPoint(x: size / 2, y: size * 0.52), radius: 460, options: [])
NSGraphicsContext.restoreGraphicsState()

// Crisp emerald inner border
NSColor(calibratedRed: 0.063, green: 0.725, blue: 0.506, alpha: 0.55).setStroke()
path.lineWidth = 14
path.stroke()

// Centered bold "G" in emerald (#10b981)
let font = NSFont.systemFont(ofSize: 500, weight: .bold)
let emerald = NSColor(calibratedRed: 0.063, green: 0.725, blue: 0.506, alpha: 1.0)
let attrs: [NSAttributedString.Key: Any] = [
    .font: font,
    .foregroundColor: emerald
]
let letter = NSAttributedString(string: "G", attributes: attrs)
let textSize = letter.size()
let textOrigin = NSPoint(
    x: (size - textSize.width) / 2,
    y: (size - textSize.height) / 2 - 12
)
letter.draw(at: textOrigin)

NSGraphicsContext.restoreGraphicsState()

let pngData = rep.representation(using: .png, properties: [:])!
try pngData.write(to: URL(fileURLWithPath: outPath))
