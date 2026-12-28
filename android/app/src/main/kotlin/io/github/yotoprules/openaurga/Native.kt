package io.github.yotoprules.openaurga

import java.nio.ByteBuffer

/** The part of the program that is written in Rust. See `crates/openaurga-android`. */
object Native {
    const val NOTHING = 0L
    const val CLOSED = -1L
    const val CHANGED = -2L

    init {
        System.loadLibrary("openaurga")
    }

    @JvmStatic external fun discover(places: String): String
    @JvmStatic external fun isPlace(place: String): Boolean
    @JvmStatic external fun isMac(mac: String): Boolean
    @JvmStatic external fun wake(ip: String, id: String, mac: String): String?

    @JvmStatic external fun start(ip: String, id: String, passcode: String, sound: Boolean, input: Boolean, quality: Int): Long
    @JvmStatic external fun stop(session: Long)
    @JvmStatic external fun setOptions(session: Long, sound: Boolean, input: Boolean, quality: Int)
    @JvmStatic external fun nextNews(session: Long, wait: Int): String?

    @JvmStatic external fun nextVideo(session: Long, to: ByteBuffer, wait: Int): Long
    @JvmStatic external fun stream(session: Long): ByteArray
    @JvmStatic external fun restartVideo(session: Long)
    @JvmStatic external fun nextSound(session: Long, to: ByteArray, wait: Int): Int
    @JvmStatic external fun soundFormat(session: Long): Long

    @JvmStatic external fun key(session: Long, key: Int, down: Boolean)
    @JvmStatic external fun stroke(session: Long, modifiers: Int, key: Int)
    @JvmStatic external fun strokeFor(character: Int): Int
    @JvmStatic external fun releaseKeys(session: Long)
    @JvmStatic external fun mouse(session: Long, buttons: Int, x: Int, y: Int, wheel: Int)
    @JvmStatic external fun mouseMove(session: Long, buttons: Int, dx: Int, dy: Int, wheel: Int)
    @JvmStatic external fun report(session: Long, data: ByteArray)
    @JvmStatic external fun paste(session: Long, text: String): Int
    @JvmStatic external fun restartDevice(session: Long)

    @JvmStatic external fun forgetBars()
    @JvmStatic external fun findBars(pixels: ByteBuffer, width: Int, height: Int): Long
}
