package io.github.yotoprules.openaurga

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class GesturesTest {
    private val seen = mutableListOf<String>()
    private var watching = false

    private val target = object : Gestures.Target {
        override val controls get() = !watching
        override fun touched(x: Float, y: Float) {}
        override fun moved(x: Float, y: Float, dx: Float, dy: Float, seconds: Float) { seen += "move ${dx.toInt()} ${dy.toInt()}" }
        override fun click(button: Int) { seen += "click $button" }
        override fun tapped() { seen += "tapped" }
        override fun hold(down: Boolean) { seen += "hold $down" }
        override fun scroll(steps: Int) { seen += "scroll $steps" }
        override fun zoom(factor: Float, x: Float, y: Float) { seen += "zoom" }
        override fun pan(dx: Float, dy: Float) { seen += "pan ${dx.toInt()} ${dy.toInt()}" }
        override fun keyboard() { seen += "keyboard" }
        override fun menu() { seen += "menu" }
    }

    private var now = 0L
    private val timers = mutableListOf<Pair<Long, () -> Unit>>()
    private val gestures = Gestures(target, { after, what ->
        val t = now + after to what
        timers += t
        return@Gestures { timers -= t }
    }, 1f)

    private fun later(ms: Long) {
        now += ms
        for (t in timers.filter { it.first <= now }) {
            timers -= t
            t.second()
        }
    }

    /** Fingers by number, at these places. */
    private fun at(vararg points: Pair<Int, Int>) {
        gestures.touch(points.mapIndexed { i, (x, y) -> Gestures.Finger(i, x.toFloat(), y.toFloat()) }, now)
        later(10)
    }

    private fun tap(fingers: Int) {
        for (n in 1..fingers) at(*Array(n) { 100 * it to 100 })
        for (n in fingers - 1 downTo 0) at(*Array(n) { 100 * it to 100 })
    }

    @Test fun `a tap clicks and two taps click twice`() {
        tap(1)
        tap(1)
        assertEquals(listOf("click 1", "click 1"), seen)
    }

    @Test fun `two fingers right-click, or open the keyboard when it happens twice`() {
        tap(2)
        assertTrue(seen.isEmpty())
        later(300)
        assertEquals(listOf("click 2"), seen)
        seen.clear()
        tap(2)
        tap(2)
        later(300)
        assertEquals(listOf("keyboard"), seen)
    }

    @Test fun `three fingers open the menu, also when the system takes them over`() {
        tap(3)
        assertEquals(listOf("menu"), seen)
        at(0 to 0)
        at(0 to 0, 100 to 0)
        at(0 to 0, 100 to 0, 200 to 0)
        gestures.cancel()
        assertEquals(listOf("menu", "menu"), seen)
        later(1000)
        assertEquals(2, seen.size)
    }

    @Test fun `one finger moves the pointer without losing the start`() {
        at(0 to 0)
        at(5 to 0)
        at(20 to 0)
        at(25 to 3)
        at()
        assertEquals(listOf("move 20 0", "move 5 3"), seen)
    }

    @Test fun `holding still and then moving drags`() {
        at(0 to 0)
        later(400)
        at(30 to 0)
        at()
        assertEquals(listOf("hold true", "move 30 0", "hold false"), seen)
    }

    @Test fun `a drag that is taken over lets go`() {
        at(0 to 0)
        later(400)
        gestures.cancel()
        assertEquals(listOf("hold true", "hold false"), seen)
    }

    @Test fun `two fingers scroll or zoom`() {
        at(0 to 0, 100 to 0)
        at(0 to 30, 100 to 30)
        at(0 to 90, 100 to 90)
        at()
        assertTrue(seen.toString(), seen.isNotEmpty() && seen.all { it.startsWith("scroll") && !it.contains("-") })
        seen.clear()
        at(0 to 0, 100 to 0)
        at(0 to 0, 160 to 0)
        at(0 to 0, 200 to 0)
        at()
        assertTrue(seen.toString(), "zoom" in seen && seen.none { it.startsWith("scroll") || it.startsWith("click") })
    }

    @Test fun `while watching or typing a finger moves the picture and a tap is still told`() {
        watching = true
        at(0 to 0)
        at(20 to 0)
        later(500)
        at()
        assertEquals(listOf("pan 20 0"), seen)
        tap(1)
        assertEquals(listOf("pan 20 0", "tapped"), seen)
        seen.clear()
        // Holding still is neither a tap nor a drag.
        at(0 to 0)
        later(1000)
        at()
        assertTrue(seen.isEmpty())
    }

    @Test fun `while watching or typing two fingers move the picture too`() {
        watching = true
        at(0 to 0, 100 to 0)
        at(0 to 30, 100 to 30)
        at(0 to 90, 100 to 90)
        at()
        assertTrue(seen.toString(), "pan 0 60" in seen && seen.none { it.startsWith("scroll") || it.startsWith("click") || it == "tapped" })
    }
}
