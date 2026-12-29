package io.github.yotoprules.openaurga

import kotlin.math.max
import kotlin.math.min

/** Where the connected computer's desktop goes in the area for it, with zooming and moving around. */
class Viewport {
    /** Size of the area. */
    private var width = 1f
    private var height = 1f
    /** Less than `height` while the keyboard covers part of it. */
    private var visible = 1f
    /** Width of the desktop divided by its height. */
    private var aspect = 16 / 9f

    var zoom = 1f
        private set
    var x = 0f
        private set
    var y = 0f
        private set
    var w = 1f
        private set
    var h = 1f
        private set

    fun area(width: Int, height: Int, visible: Int) {
        this.width = max(width, 1).toFloat()
        this.height = max(height, 1).toFloat()
        this.visible = visible.coerceIn(1, max(height, 1)).toFloat()
        settle()
    }

    fun shape(aspect: Float) {
        if (aspect.isFinite() && aspect > 0) this.aspect = aspect
        settle()
    }

    fun reset() {
        zoom = 1f
        settle()
    }

    /** Makes everything larger by `factor`, except that the point below the fingers stays where it is. */
    fun zoomBy(factor: Float, atX: Float, atY: Float) {
        val (px, py) = toDesktop(atX, atY)
        zoom = (zoom * factor).coerceIn(1f, MAX)
        if (zoom < 1.02f) zoom = 1f
        measure()
        x = atX - px * w
        y = atY - py * h
        settle()
    }

    fun pan(dx: Float, dy: Float) {
        x += dx
        y += dy
        settle()
    }

    /** Moves the picture so that this point of the desktop, in 0..1, can be seen. */
    fun follow(px: Float, py: Float) {
        val (left, top) = width * MARGIN to visible * MARGIN
        val (sx, sy) = x + px * w to y + py * h
        x += max(left - sx, 0f) + min(width - left - sx, 0f)
        y += max(top - sy, 0f) + min(visible - top - sy, 0f)
        settle()
    }

    /** A point of the area as a point of the desktop, in 0..1 if it is inside. */
    fun toDesktop(atX: Float, atY: Float) = Pair((atX - x) / w, (atY - y) / h)

    private fun measure() {
        val base = min(width, height * aspect)
        w = base * zoom
        h = base / aspect * zoom
    }

    private fun settle() {
        measure()
        x = place(x, w, width)
        y = place(y, h, visible)
    }

    /** Centres what fits, and leaves no gap at the sides of what doesn't. */
    private fun place(at: Float, size: Float, room: Float) = if (size <= room) (room - size) / 2 else at.coerceIn(room - size, 0f)

    companion object {
        const val MAX = 5f
        private const val MARGIN = 0.15f
    }
}
