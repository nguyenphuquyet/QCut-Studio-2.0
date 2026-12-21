// Build a macOS-style app icon (rounded square with the standard transparent
// margin) from the shared square logo, so the icon matches the size/shape of
// other apps in the Dock.
//
// Usage: swift installer/macos/make_icon.swift <input.png> <output-1024.png>

import AppKit
import Foundation

guard CommandLine.arguments.count >= 3 else {
    FileHandle.standardError.write(Data("usage: make_icon.swift <input> <output>\n".utf8))
    exit(2)
}
let inputPath = CommandLine.arguments[1]
let outputPath = CommandLine.arguments[2]

guard let source = NSImage(contentsOfFile: inputPath) else {
    FileHandle.standardError.write(Data("cannot read \(inputPath)\n".utf8))
    exit(3)
}

let canvas: Int = 1024
let inset: CGFloat = 100
let side: CGFloat = CGFloat(canvas) - inset * 2
// Apple's macOS icon grid: 824×824 artwork inside a 1024×1024 canvas.
let radius: CGFloat = 185

guard
    let rep = NSBitmapImageRep(
        bitmapDataPlanes: nil,
        pixelsWide: canvas,
        pixelsHigh: canvas,
        bitsPerSample: 8,
        samplesPerPixel: 4,
        hasAlpha: true,
        isPlanar: false,
        colorSpaceName: .deviceRGB,
        bytesPerRow: 0,
        bitsPerPixel: 0
    )
else {
    FileHandle.standardError.write(Data("cannot allocate bitmap\n".utf8))
    exit(4)
}

NSGraphicsContext.saveGraphicsState()
NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
NSColor.clear.setFill()
NSRect(x: 0, y: 0, width: CGFloat(canvas), height: CGFloat(canvas)).fill(using: .copy)
let rect = NSRect(x: inset, y: inset, width: side, height: side)
let clip = NSBezierPath(roundedRect: rect, xRadius: radius, yRadius: radius)
clip.addClip()
source.draw(
    in: rect,
    from: NSRect(origin: .zero, size: source.size),
    operation: .sourceOver,
    fraction: 1.0
)
NSGraphicsContext.restoreGraphicsState()

guard let png = rep.representation(using: .png, properties: [:]) else {
    FileHandle.standardError.write(Data("cannot encode png\n".utf8))
    exit(5)
}
do {
    try png.write(to: URL(fileURLWithPath: outputPath))
} catch {
    FileHandle.standardError.write(Data("cannot write \(outputPath): \(error)\n".utf8))
    exit(6)
}