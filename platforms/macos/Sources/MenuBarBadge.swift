import AppKit

/// The two menu bar badges, drawn once as plain strokes.
///
/// The status item redraws its image many times a day. Laying out text in that drawing handler let
/// a CoreText exception terminate the app (v0.0.5), so the letters are paths and need no font.
enum MenuBarBadge {
    static let vietnamese = make(filled: true) { box in
        let path = NSBezierPath()
        path.move(to: NSPoint(x: box.minX, y: box.maxY))
        path.line(to: NSPoint(x: box.midX, y: box.minY))
        path.line(to: NSPoint(x: box.maxX, y: box.maxY))
        return path
    }

    static let english = make(filled: false) { box in
        let path = NSBezierPath()
        path.move(to: NSPoint(x: box.maxX, y: box.maxY))
        path.line(to: NSPoint(x: box.minX, y: box.maxY))
        path.line(to: NSPoint(x: box.minX, y: box.minY))
        path.line(to: NSPoint(x: box.maxX, y: box.minY))
        path.move(to: NSPoint(x: box.minX, y: box.midY))
        path.line(to: NSPoint(x: box.maxX - 0.75, y: box.midY))
        return path
    }

    private static func make(filled: Bool, letter: @escaping (NSRect) -> NSBezierPath) -> NSImage {
        let image = NSImage(size: NSSize(width: 20, height: 18), flipped: false) { rect in
            let box = rect.insetBy(dx: 1, dy: 1.5)
            let frame = NSBezierPath(roundedRect: box, xRadius: 4, yRadius: 4)
            NSColor.black.set()
            if filled {
                frame.fill()
                // Cut the letter out so the template image adapts to light and dark menu bars.
                NSGraphicsContext.current?.compositingOperation = .destinationOut
            } else {
                frame.lineWidth = 1.25
                frame.stroke()
            }

            let width: CGFloat = filled ? 7 : 5
            let glyph = letter(NSRect(x: box.midX - width / 2, y: box.midY - 4, width: width, height: 8))
            glyph.lineWidth = 1.75
            glyph.lineJoinStyle = .round
            glyph.lineCapStyle = .round
            glyph.stroke()
            return true
        }
        image.isTemplate = true
        return image
    }
}
