package io.github.yotoprules.openaurga

import kotlin.math.abs
import kotlin.math.hypot

/**
 * Tells what fingers on the picture or the trackpad mean:
 *
 * - tap: left click, with two fingers right click, with three the menu
 * - tap twice with two fingers: keyboard
 * - move: move the pointer, with two fingers scroll
 * - hold, then move: drag
 * - pinch: zoom
 */
class Gestures(private val to: Target, private val later: Later, density: Float) {
    interface Target {
        /** False while only watching. One finger then moves a zoomed picture. */
        val controls: Boolean

        /** A finger was put down here, before it is known what for. */
        fun touched(x: Float, y: Float)
        fun moved(x: Float, y: Float, dx: Float, dy: Float, seconds: Float)
        fun click(button: Int)

        /** A tap with one finger while [controls] is false. */
        fun tapped()
        fun hold(down: Boolean)
        /** Turns of a mouse wheel. Up is positive. */
        fun scroll(steps: Int)
        fun zoom(factor: Float, x: Float, y: Float)
        fun pan(dx: Float, dy: Float)
        fun keyboard()
        fun menu()
    }

    /** Runs something after some milliseconds. Returns a function that calls it off. */
    fun interface Later {
        fun run(after: Long, what: () -> Unit): () -> Unit
    }

    class Finger(val id: Int, val x: Float, val y: Float)

    private enum class Doing { NOTHING, WAITING, MOVING, HOLDING, TWO, SCROLLING, ZOOMING, OVER }

    private val slop = 10 * density
    private val wheel = 22 * density
    private var doing = Doing.NOTHING
    private var fingers = emptyMap<Int, Finger>()
    private var start = emptyMap<Int, Finger>()
    private var began = 0L
    private var last = 0L
    private var most = 0
    private var still = true
    private var rest = 0f
    private var holdTimer: (() -> Unit)? = null
    /** Set for a moment after a tap with two fingers, which may become a double tap. */
    private var rightClick: (() -> Unit)? = null

    /** `now` holds every finger that touches the screen after this event, and `time` is in milliseconds. */
    fun touch(now: List<Finger>, time: Long) {
        val before = fingers
        fingers = now.associateBy { it.id }
        when {
            before.isEmpty() && now.isEmpty() -> return
            before.isEmpty() -> begin(time)
            now.isEmpty() -> return end(time)
        }
        if (fingers.keys != before.keys) changed(before, time) else move(before, time)
        last = time
    }

    /** The system took the touch over. With three fingers, some phones do so to wait for a screenshot gesture. */
    fun cancel() {
        val menu = most == 3 && still && fingers.size == 3
        stop()
        if (menu) to.menu()
    }

    private fun begin(time: Long) {
        began = time
        last = time
        most = 0
        still = true
        rest = 0f
        doing = Doing.WAITING
        val f = fingers.values.first()
        to.touched(f.x, f.y)
        if (to.controls) {
            holdTimer = later.run(HOLD) {
                if (doing == Doing.WAITING && still) {
                    doing = Doing.HOLDING
                    to.hold(true)
                }
            }
        }
    }

    private fun changed(before: Map<Int, Finger>, time: Long) {
        // Only the fingers that stay count for what comes next.
        start = fingers.mapValues { (id, f) -> if (id in before) start[id] ?: f else f }
        if (fingers.size > most) {
            most = fingers.size
            if (most > 1) {
                stopTimer()
                if (doing == Doing.HOLDING) {
                    to.hold(false)
                    still = false
                }
                doing = if (most == 2 && doing != Doing.MOVING) Doing.TWO else Doing.OVER
                if (most == 2 && doing == Doing.OVER && time - began < TAP) {
                    // The second finger came down while the first already moved.
                    doing = Doing.TWO
                    start = fingers
                }
            }
        } else if (doing != Doing.TWO && doing != Doing.HOLDING) {
            doing = Doing.OVER
        }
    }

    private fun move(before: Map<Int, Finger>, time: Long) {
        if (still && fingers.any { (id, f) -> start[id]?.let { hypot(f.x - it.x, f.y - it.y) > slop } == true }) still = false
        when (doing) {
            Doing.WAITING -> if (!still) {
                stopTimer()
                doing = Doing.MOVING
                // Catch up with what was held back while this could still have become a tap.
                one(start, time)
            }
            Doing.MOVING, Doing.HOLDING -> one(before, time)
            Doing.TWO -> if (!still && fingers.size == 2) {
                val (a, b) = fingers.keys.toList()
                val spread = abs(distance(fingers, a, b) - distance(start, a, b))
                val shift = hypot(middleX(fingers) - middleX(start), middleY(fingers) - middleY(start))
                if (spread > slop || shift > slop) {
                    doing = if (spread > shift || !to.controls) Doing.ZOOMING else Doing.SCROLLING
                }
            }
            Doing.SCROLLING -> {
                rest += middleY(fingers) - middleY(before)
                val steps = (rest / wheel).toInt()
                rest -= steps * wheel
                if (steps != 0) to.scroll(steps)
            }
            Doing.ZOOMING -> if (fingers.size == 2) {
                val (a, b) = fingers.keys.toList()
                val was = distance(before, a, b)
                if (was > 1) to.zoom(distance(fingers, a, b) / was, middleX(before), middleY(before))
                to.pan(middleX(fingers) - middleX(before), middleY(fingers) - middleY(before))
            }
            Doing.NOTHING, Doing.OVER -> {}
        }
    }

    private fun one(from: Map<Int, Finger>, time: Long) {
        val f = fingers.values.first()
        val b = from[f.id] ?: return
        if (to.controls) {
            to.moved(f.x, f.y, f.x - b.x, f.y - b.y, (time - last).coerceAtLeast(1) / 1000f)
        } else {
            to.pan(f.x - b.x, f.y - b.y)
        }
    }

    private fun end(time: Long) {
        val tap = still && time - began < when (most) { 1 -> HOLD; 2 -> TAP; else -> SLOW_TAP }
        val (count, was) = most to doing
        if (was == Doing.HOLDING) to.hold(false)
        val waiting = rightClick
        stop()
        if (!tap || was == Doing.HOLDING) return
        when (count) {
            1 -> if (to.controls) to.click(LEFT) else to.tapped()
            2 -> if (waiting != null) {
                waiting()
                rightClick = null
                to.keyboard()
            } else {
                val off = later.run(TWICE) {
                    rightClick = null
                    if (to.controls) to.click(RIGHT)
                }
                rightClick = off
            }
            3 -> to.menu()
        }
    }

    private fun stop() {
        stopTimer()
        if (doing == Doing.HOLDING && fingers.isNotEmpty()) to.hold(false)
        doing = Doing.NOTHING
        fingers = emptyMap()
        start = emptyMap()
    }

    private fun stopTimer() {
        holdTimer?.invoke()
        holdTimer = null
    }

    private fun distance(of: Map<Int, Finger>, a: Int, b: Int): Float {
        val (p, q) = (of[a] ?: return 0f) to (of[b] ?: return 0f)
        return hypot(p.x - q.x, p.y - q.y)
    }

    private fun middleX(of: Map<Int, Finger>) = of.values.map { it.x }.average().toFloat()
    private fun middleY(of: Map<Int, Finger>) = of.values.map { it.y }.average().toFloat()

    companion object {
        const val LEFT = 1
        const val RIGHT = 2
        private const val HOLD = 400L
        private const val TAP = 500L
        /** Three fingers rarely land together. */
        private const val SLOW_TAP = 800L
        private const val TWICE = 260L
    }
}
