package io.github.yotoprules.openaurga

import android.content.Context
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/** A small text log for finding problems. Never holds passcodes, typed text or pictures. */
object Log {
    private const val MAX_SIZE = 1L shl 20
    private var file: File? = null
    private val time = SimpleDateFormat("yyyy-MM-dd HH:mm:ss.SSS", Locale.US)

    @Volatile var on = true

    @Synchronized
    fun open(context: Context) {
        if (file != null) return
        val f = File(context.filesDir, "openaurga-log.txt")
        if (f.length() > MAX_SIZE) f.delete()
        file = f
    }

    @Synchronized
    fun line(text: String) {
        if (!on) return
        runCatching { file?.appendText("${time.format(Date())} $text\n") }
    }

    @Synchronized
    fun read(): ByteArray = runCatching { file?.readBytes() }.getOrNull() ?: ByteArray(0)
}
