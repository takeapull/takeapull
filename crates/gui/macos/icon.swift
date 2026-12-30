// Draws the icon of the app into a folder that `iconutil` turns into an .icns file: swift icon.swift AppIcon.iconset
// The same for Windows, with the small versions and without a shadow: swift macos/icon.swift windows/icon.ico
//
// It is the row of four dots of the first screen seen closer: four riders behind one another, the leader in the wind.
// `docs/design.md` describes it, in the section "Logo".
import AppKit
import SwiftUI

let room = CGColor(srgbRed: 0x0c / 255, green: 0x0c / 255, blue: 0x0e / 255, alpha: 1)
let ivory = CGColor(srgbRed: 0xf3 / 255, green: 0xf2 / 255, blue: 0xeb / 255, alpha: 1)
let lime = CGColor(srgbRed: 0xc6 / 255, green: 0xf4 / 255, blue: 0x32 / 255, alpha: 1)

/// The outline that macOS 26 gives its own icons, as measured on them. An icon with another one gets a grey plate.
func body(inset: CGFloat) -> CGPath {
    let place = CGRect(x: 100, y: 100, width: 824, height: 824).insetBy(dx: inset, dy: inset)
    return RoundedRectangle(cornerRadius: 214 - inset, style: .continuous).path(in: place).cgPath
}

/// Everything is drawn in units of the largest icon, which has 1024 pixels.
func icon(_ pixels: Int, shadow: Bool = true) -> CGImage {
    let space = CGColorSpace(name: CGColorSpace.sRGB)!
    let picture = CGContext(
        data: nil, width: pixels, height: pixels, bitsPerComponent: 8, bytesPerRow: 0, space: space,
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    let one = CGFloat(pixels) / 1024
    picture.scaleBy(x: one, y: one)

    picture.saveGState()
    // a shadow is not scaled with the rest
    let below = CGSize(width: 0, height: -10 * one)
    if shadow {
        picture.setShadow(offset: below, blur: 22 * one, color: CGColor(gray: 0, alpha: 0.35))
    }
    picture.addPath(body(inset: 0))
    picture.setFillColor(room)
    picture.fillPath()
    picture.restoreGState()

    func disc(_ x: CGFloat, _ radius: CGFloat, _ colour: CGColor) {
        picture.setFillColor(colour)
        picture.fillEllipse(in: CGRect(x: x - radius, y: 512 - radius, width: 2 * radius, height: 2 * radius))
    }
    // from the last rider to the leader, each with free ground around him
    let row: [(CGFloat, CGFloat, CGColor)] = [(368, 0, ivory), (454, 30, ivory), (540, 30, ivory), (656, 60, lime)]
    for (x, gap, colour) in row {
        disc(x, 190 + gap, room)
        disc(x, 190, colour)
    }

    // without this thin line the body is lost on a dark Dock
    picture.addPath(body(inset: 0))
    picture.addPath(body(inset: 5))
    picture.setFillColor(ivory.copy(alpha: 0.18)!)
    picture.fillPath(using: .evenOdd)
    return picture.makeImage()!
}

/// A version that is drawn for its pixels: how many it has, how wide the body is, and of the discs how many there are, how
/// wide each is, how far it is to the next one, and how much ground is free around it.
struct Small {
    let pixels, body, count, disc, next, free: CGFloat
}
let smallest = Small(pixels: 16, body: 14, count: 3, disc: 6, next: 2, free: 1)
let small = Small(pixels: 32, body: 26, count: 4, disc: 10, next: 4, free: 2)

func icon(_ pixels: Int, as own: Small) -> CGImage {
    let space = CGColorSpace(name: CGColorSpace.sRGB)!
    let picture = CGContext(
        data: nil, width: pixels, height: pixels, bitsPerComponent: 8, bytesPerRow: 0, space: space,
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    picture.scaleBy(x: CGFloat(pixels) / own.pixels, y: CGFloat(pixels) / own.pixels)
    let middle = own.pixels / 2
    let edge = middle - own.body / 2
    let place = CGRect(x: edge, y: edge, width: own.body, height: own.body)
    let corner = own.body * 214 / 824
    picture.setFillColor(room)
    picture.addPath(RoundedRectangle(cornerRadius: corner, style: .continuous).path(in: place).cgPath)
    picture.fillPath()
    for i in 0..<Int(own.count) {
        let x = middle + (CGFloat(i) - (own.count - 1) / 2) * own.next
        for (radius, colour) in [
            (own.disc / 2 + own.free, room), (own.disc / 2, i == Int(own.count) - 1 ? lime : ivory),
        ] {
            picture.setFillColor(colour)
            picture.fillEllipse(in: CGRect(x: x - radius, y: middle - radius, width: 2 * radius, height: 2 * radius))
        }
    }
    return picture.makeImage()!
}

func png(_ picture: CGImage) -> Data {
    NSBitmapImageRep(cgImage: picture).representation(using: .png, properties: [:])!
}

/// The file for Windows: a list of the pictures, and then the pictures.
func ico(_ sizes: [Int]) -> Data {
    let pictures = sizes.map { size in
        switch size {
        case ..<32: png(icon(size, as: smallest))
        case ..<64: png(icon(size, as: small))
        default: png(icon(size, shadow: false))
        }
    }
    func number(_ own: Int, _ bytes: Int) -> [UInt8] { (0..<bytes).map { UInt8(own >> (8 * $0) & 255) } }
    var file = Data(number(0, 2) + number(1, 2) + number(sizes.count, 2))
    var begins = 6 + 16 * sizes.count
    for (size, picture) in zip(sizes, pictures) {
        // 256 is written as 0; then no palette, one plane and 32 bits a pixel
        file.append(contentsOf: number(size & 255, 1) + number(size & 255, 1) + number(0, 2))
        file.append(contentsOf: number(1, 2) + number(32, 2) + number(picture.count, 4) + number(begins, 4))
        begins += picture.count
    }
    return pictures.reduce(file, +)
}

let folder = URL(fileURLWithPath: CommandLine.arguments[1])
if folder.pathExtension == "ico" {
    try ico([16, 20, 24, 32, 40, 48, 64, 256]).write(to: folder)
    exit(0)
}
try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
// None of 16 and 32 pixels: macOS 26 puts these on a grey plate, whatever their outline, and scales the others well.
for (name, pixels) in [
    ("32x32@2x", 64), ("128x128", 128), ("128x128@2x", 256), ("256x256", 256), ("256x256@2x", 512), ("512x512", 512),
    ("512x512@2x", 1024),
] {
    try png(icon(pixels)).write(to: folder.appendingPathComponent("icon_\(name).png"))
}
