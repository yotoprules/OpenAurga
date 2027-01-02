import Foundation

/// Where the connected computer's desktop goes in the area for it, with zooming and moving around.
struct Viewport {
    static let most = 5.0
    private static let margin = 0.15

    /// Size of the area.
    private var width = 1.0
    private var height = 1.0
    /// Less than `height` while the keyboard covers part of it.
    private var visible = 1.0
    /// Width of the desktop divided by its height.
    private var aspect = 16.0 / 9

    private(set) var zoom = 1.0
    private(set) var x = 0.0
    private(set) var y = 0.0
    private(set) var w = 1.0
    private(set) var h = 1.0

    mutating func area(width: Double, height: Double, visible: Double) {
        self.width = max(width, 1)
        self.height = max(height, 1)
        self.visible = min(max(visible, 1), self.height)
        settle()
    }

    mutating func shape(_ aspect: Double) {
        if aspect.isFinite && aspect > 0 { self.aspect = aspect }
        settle()
    }

    mutating func reset() {
        zoom = 1
        settle()
    }

    /// Makes everything larger by `factor`, except that the point below the fingers stays where it is.
    mutating func zoom(by factor: Double, atX: Double, atY: Double) {
        let p = toDesktop(atX, atY)
        zoom = min(max(zoom * factor, 1), Viewport.most)
        if zoom < 1.02 { zoom = 1 }
        measure()
        x = atX - p.x * w
        y = atY - p.y * h
        settle()
    }

    mutating func pan(dx: Double, dy: Double) {
        x += dx
        y += dy
        settle()
    }

    /// Moves the picture so that this point of the desktop, in 0..1, can be seen.
    mutating func follow(_ px: Double, _ py: Double) {
        let (left, top) = (width * Viewport.margin, visible * Viewport.margin)
        let (sx, sy) = (x + px * w, y + py * h)
        x += max(left - sx, 0) + min(width - left - sx, 0)
        y += max(top - sy, 0) + min(visible - top - sy, 0)
        settle()
    }

    /// A point of the area as a point of the desktop, in 0..1 if it is inside.
    func toDesktop(_ atX: Double, _ atY: Double) -> (x: Double, y: Double) { ((atX - x) / w, (atY - y) / h) }

    private mutating func measure() {
        let base = min(width, height * aspect)
        w = base * zoom
        h = base / aspect * zoom
    }

    private mutating func settle() {
        measure()
        x = place(x, w, width)
        y = place(y, h, visible)
    }

    /// Centres what fits, and leaves no gap at the sides of what doesn't.
    private func place(_ at: Double, _ size: Double, _ room: Double) -> Double {
        size <= room ? (room - size) / 2 : min(max(at, room - size), 0)
    }
}
