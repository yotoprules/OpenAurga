package io.github.yotoprules.openaurga

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class PartsTest {
    private val close = 0.01f

    @Test fun `the desktop fits its place and keeps its shape`() {
        val v = Viewport()
        v.shape(16 / 9f)
        v.area(2400, 1080, 1080)
        assertEquals(listOf(240, 0, 1920, 1080), listOf(v.x, v.y, v.w, v.h).map { Math.round(it) })
        v.area(1080, 700, 700)
        assertEquals(listOf(0, 46, 1080, 608), listOf(v.x, v.y, v.w, v.h).map { Math.round(it) })
    }

    @Test fun `zooming keeps the point below the fingers`() {
        val v = Viewport()
        v.shape(16 / 9f)
        v.area(1920, 1080, 1080)
        val before = v.toDesktop(500f, 300f)
        v.zoomBy(2f, 500f, 300f)
        val after = v.toDesktop(500f, 300f)
        assertEquals(before.first, after.first, close)
        assertEquals(before.second, after.second, close)
        v.pan(9999f, 9999f)
        assertEquals(0f, v.x, close)
        v.zoomBy(0.01f, 0f, 0f)
        assertEquals(1f, v.zoom, close)
        assertEquals(1920f, v.w, close)
    }

    @Test fun `the picture follows the pointer above the keyboard`() {
        val v = Viewport()
        v.shape(16 / 9f)
        v.area(1920, 1080, 500)
        v.follow(0.5f, 0.95f)
        val y = v.y + 0.95f * v.h
        assertEquals(true, y in 0f..500f)
    }

    @Test fun `corrected words are deleted only as far as they changed`() {
        val out = StringBuilder()
        val c = Composing({ out.append(it) }, { out.append("<$it>") })
        c.change("hel")
        c.change("hell")
        c.commit("help ")
        c.change("a")
        assertEquals("hell<1>p a", out.toString())
    }

    @Test fun `touch reports have the form that the AURGA passes on`() {
        val r = TouchReports.windows(listOf(TouchReports.Finger(0, 1f, 0.5f, true)), 5)
        assertEquals(1, r.size)
        val b = r[0].map { it.toInt() and 255 }
        assertEquals(69, b.size)
        assertEquals(listOf(3, 4, 1, 64, 255, 15, 255, 15, 255, 7, 255, 7, 40, 0, 40, 0), b.take(16))
        assertEquals(listOf(50, 0, 1), b.takeLast(3))
        assertEquals(2, TouchReports.windows(listOf(TouchReports.Finger(0, 1f, 0.5f, false)), 5).size)
        assertEquals(listOf(3, 16, 33, 124, 41, 54, 31, 0, 8), TouchReports.single(TouchReports.Finger(0, 0.5f, 0.5f, true)).take(9).map { it.toInt() and 255 })
    }

    @Test fun `a touchscreen covers the black bars that are cut off`() {
        // A desktop of 1600x900 in a signal of 1600x1200.
        assertEquals(0.125f, TouchReports.withBars(0f, 150, 900, 1200), 1e-6f)
        assertEquals(0.5f, TouchReports.withBars(0.5f, 150, 900, 1200), 1e-6f)
        assertEquals(0.875f, TouchReports.withBars(1f, 150, 900, 1200), 1e-6f)
        assertEquals(0.3f, TouchReports.withBars(0.3f, 0, 1600, 1600), 1e-6f)
        assertEquals(0.3f, TouchReports.withBars(0.3f, 0, 0, 0), 1e-6f)
    }

    @Test fun `only newer versions with an app for Android count`() {
        fun release(tag: String, vararg files: String) = """{"tag_name":"$tag","assets":[${files.joinToString { """{"name":"$it"}""" }}]}"""
        val list = "[${release("v0.7.0", "OpenAurga-setup.exe")},${release("v0.6.0", "OpenAurga.apk")},${release("v0.10.0", "OpenAurga.apk")},${release("odd", "x.apk")}]"
        assertEquals("0.10.0", Net.newest(list, "0.5.0"))
        assertNull(Net.newest(list, "0.10.0"))
        assertNull(Net.newest("[]", "0.5.0"))
    }

    @Test fun `finds the checksum of the app`() {
        val (a, b) = "A".repeat(64) to "b".repeat(64)
        assertEquals("a".repeat(64), Net.sumOf("$b  OpenAurga.apk.txt\n$a  OpenAurga.apk\n", "OpenAurga.apk"))
        assertEquals(b, Net.sumOf("$b *OpenAurga.apk\r\n", "OpenAurga.apk"))
        for (bad in listOf("", "Not Found", "abc  OpenAurga.apk", "$b  other.apk")) assertNull(Net.sumOf(bad, "OpenAurga.apk"))
    }
}
