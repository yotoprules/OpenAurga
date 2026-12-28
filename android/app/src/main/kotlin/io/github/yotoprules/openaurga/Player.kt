package io.github.yotoprules.openaurga

import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioTrack
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaCodecList
import android.media.MediaFormat
import android.os.Build
import android.os.Process
import android.view.Surface
import java.nio.ByteBuffer
import java.util.concurrent.atomic.AtomicLong
import kotlin.concurrent.thread

/** Decodes the video of a session straight onto a surface. */
class VideoPlayer(
    private val session: Long,
    private val surface: Surface,
    private val software: Boolean,
    /** Called on another thread with the size of the pictures. */
    private val onSize: (Int, Int) -> Unit,
) {
    @Volatile private var running = true
    private var hevc = false
    private var failures = 0
    /** Pictures shown, and the microseconds they spent in the decoder. */
    val shown = AtomicLong()
    val decodeTime = AtomicLong()

    private val worker = thread(name = "video") {
        Process.setThreadPriority(Process.THREAD_PRIORITY_DISPLAY)
        run()
    }

    /** The surface may go away once this returns. */
    fun stop() {
        running = false
        worker.join()
    }

    private fun run() {
        Native.restartVideo(session)
        val first = Native.stream(session)
        hevc = first[0] == 1.toByte()
        if (first.size == 1 && !waitForStream()) return
        while (running) {
            try {
                if (!decode()) return
            } catch (e: Exception) {
                // MediaCodec reports everything from a lost decoder to a broken stream this way.
                failures++
                Log.line("video: starting over: $e")
                Thread.sleep(100)
                Native.restartVideo(session)
            }
        }
    }

    private fun learn() {
        val info = Native.stream(session)
        hevc = info[0] == 1.toByte()
        Log.line("video: parameter sets ${info.drop(1).joinToString("") { "%02x".format(it) }}")
    }

    private fun waitForStream(): Boolean {
        val none = ByteBuffer.allocateDirect(1)
        while (running) {
            when (Native.nextVideo(session, none, 100)) {
                Native.CLOSED -> return false
                Native.CHANGED -> return true.also { learn() }
            }
        }
        return false
    }

    /** Runs one decoder. Returns false once the session has ended, and true if a new decoder is needed. */
    private fun decode(): Boolean {
        val codec = open()
        val output = Output(codec)
        try {
            var sent = 0
            val began = System.nanoTime()
            while (running) {
                output.check()
                val i = codec.dequeueInputBuffer(20_000)
                if (i < 0) continue
                val buffer = codec.getInputBuffer(i) ?: continue
                var size = Native.NOTHING
                while (running && size == Native.NOTHING) {
                    output.check()
                    if (output.pictures == 0L && sent > 20 && System.nanoTime() - began > 3_000_000_000) error("no pictures come out")
                    size = Native.nextVideo(session, buffer, 50)
                }
                when {
                    size > 0 -> {
                        codec.queueInputBuffer(i, 0, size.toInt(), System.nanoTime() / 1000, 0)
                        sent++
                    }
                    size == Native.CHANGED -> return true.also { learn() }
                    size == Native.CLOSED -> return false
                    // It didn't fit. The buffer goes back empty.
                    else -> codec.queueInputBuffer(i, 0, 0, 0, 0)
                }
            }
            return true
        } finally {
            output.stop()
            runCatching { codec.stop() }
            codec.release()
        }
    }

    private fun open(): MediaCodec {
        val mime = if (hevc) MediaFormat.MIMETYPE_VIDEO_HEVC else MediaFormat.MIMETYPE_VIDEO_AVC
        val soft = if (software || failures >= 3) softwareDecoder(mime) else null
        // Not every decoder takes the wishes for a short delay, so the last try goes without.
        var problem: Exception? = null
        for (wishes in listOf(true, false)) {
            val codec = if (soft != null) MediaCodec.createByCodecName(soft) else MediaCodec.createDecoderByType(mime)
            // Only a guess. The decoder reads the real size from the stream.
            val format = MediaFormat.createVideoFormat(mime, 1920, 1080)
            format.setInteger(MediaFormat.KEY_MAX_INPUT_SIZE, 4 shl 20)
            if (wishes) wishFor(format, codec.name, codec.codecInfo.getCapabilitiesForType(mime))
            try {
                codec.configure(format, surface, null, 0)
                codec.start()
                Log.line("video: decoding ${if (hevc) "H.265" else "H.264"} with ${codec.name}, short delay asked for: $wishes")
                return codec
            } catch (e: Exception) {
                codec.release()
                problem = e
                Log.line("video: ${codec.runCatching { name }.getOrDefault("decoder")} refused: $e")
            }
        }
        throw problem!!
    }

    /** Asks for no buffering, in the general way and in the ways of the makers of phone chips. */
    private fun wishFor(format: MediaFormat, name: String, can: MediaCodecInfo.CodecCapabilities) {
        format.setInteger(MediaFormat.KEY_PRIORITY, 0)
        if (Build.VERSION.SDK_INT >= 30 && can.isFeatureSupported(MediaCodecInfo.CodecCapabilities.FEATURE_LowLatency)) {
            format.setInteger(MediaFormat.KEY_LOW_LATENCY, 1)
        }
        val n = name.lowercase()
        when {
            "qcom" in n || "qti" in n -> {
                format.setInteger(MediaFormat.KEY_OPERATING_RATE, Short.MAX_VALUE.toInt())
                format.setInteger("vendor.qti-ext-dec-low-latency.enable", 1)
                format.setInteger("vendor.qti-ext-dec-picture-order.enable", 1)
            }
            "exynos" in n -> format.setInteger("vendor.rtc-ext-dec-low-latency.enable", 1)
            "mtk" in n -> format.setInteger("vdec-lowlatency", 1)
            "hisi" in n -> {
                format.setInteger("vendor.hisi-ext-low-latency-video-dec.video-scene-for-low-latency-req", 1)
                format.setInteger("vendor.hisi-ext-low-latency-video-dec.video-scene-for-low-latency-rdy", -1)
            }
        }
    }

    private fun softwareDecoder(mime: String): String? = MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos.firstOrNull {
        val soft = if (Build.VERSION.SDK_INT >= 29) it.isSoftwareOnly else it.name.startsWith("OMX.google.") || it.name.startsWith("c2.android.")
        soft && !it.isEncoder && it.supportedTypes.any { t -> t.equals(mime, true) }
    }?.name

    /** Shows what the decoder has finished, always the newest picture. */
    private inner class Output(private val codec: MediaCodec) {
        @Volatile private var on = true
        @Volatile private var problem: Exception? = null
        @Volatile var pictures = 0L

        private val worker = thread(name = "video output") {
            Process.setThreadPriority(Process.THREAD_PRIORITY_DISPLAY)
            try {
                val info = MediaCodec.BufferInfo()
                while (on) {
                    var i = next(info, 50_000)
                    if (i < 0) continue
                    while (true) {
                        val newer = next(info, 0)
                        if (newer < 0) break
                        codec.releaseOutputBuffer(i, false)
                        i = newer
                    }
                    codec.releaseOutputBuffer(i, true)
                    pictures++
                    shown.incrementAndGet()
                    decodeTime.addAndGet(System.nanoTime() / 1000 - info.presentationTimeUs)
                }
            } catch (e: Exception) {
                if (on) problem = e
            }
        }

        private fun next(info: MediaCodec.BufferInfo, wait: Long): Int {
            val i = codec.dequeueOutputBuffer(info, wait)
            if (i == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED) {
                val f = codec.outputFormat
                val cut = f.containsKey("crop-right") && f.containsKey("crop-bottom")
                val w = if (cut) f.getInteger("crop-right") - f.getInteger("crop-left") + 1 else f.getInteger(MediaFormat.KEY_WIDTH)
                val h = if (cut) f.getInteger("crop-bottom") - f.getInteger("crop-top") + 1 else f.getInteger(MediaFormat.KEY_HEIGHT)
                Log.line("video: $w x $h")
                onSize(w, h)
            }
            return i
        }

        fun check() {
            problem?.let { throw it }
        }

        fun stop() {
            on = false
            worker.join()
        }
    }
}

/** Plays the sound of a session with as little delay as arrival times allow. */
class SoundPlayer(private val session: Long) {
    @Volatile private var running = true
    @Volatile var muted = false

    private val worker = thread(name = "sound") {
        Process.setThreadPriority(Process.THREAD_PRIORITY_URGENT_AUDIO)
        run()
    }

    fun stop() {
        running = false
        worker.join()
    }

    private fun run() {
        var track: AudioTrack? = null
        val data = ByteArray(1 shl 16)
        var frame = 4
        var rate = 48000
        var written = 0L
        var playing = false
        var kept = 0
        try {
            while (running) {
                val n = Native.nextSound(session, data.takeIf { kept == 0 } ?: spare, 100)
                if (n == Native.CLOSED.toInt()) return
                if (n == Native.CHANGED.toInt()) {
                    track?.release()
                    val format = Native.soundFormat(session)
                    val channels = (format shr 32).toInt()
                    rate = format.toInt()
                    frame = channels * 2
                    written = 0
                    playing = false
                    kept = 0
                    track = open(channels, rate)
                    continue
                }
                val t = track ?: continue
                if (n > 0 && kept > 0) {
                    val room = minOf(n, data.size - kept)
                    System.arraycopy(spare, 0, data, kept, room)
                    kept += room
                } else if (n > 0) {
                    kept = n
                }
                if (kept == 0) continue
                fun bytes(ms: Int) = rate * ms / 1000 * frame
                val queued = if (playing) (written - (t.playbackHeadPosition.toLong() and 0xffffffffL)) * frame else 0
                if (playing && queued <= 0) {
                    // It ran dry, so collect some again.
                    t.pause()
                    t.flush()
                    written = 0
                    playing = false
                }
                val total = maxOf(queued, 0) + kept
                if (!playing && total < bytes(START_MS)) continue
                val whole = kept / frame * frame
                // Too far behind the picture, so this part is skipped.
                if (total <= bytes(MAX_MS)) {
                    if (muted) data.fill(0, 0, whole)
                    if (!playing) t.play()
                    playing = true
                    val done = t.write(data, 0, whole, AudioTrack.WRITE_BLOCKING)
                    if (done < 0) {
                        Log.line("sound: output stopped ($done)")
                        t.release()
                        track = open(frame / 2, rate)
                        written = 0
                        playing = false
                    } else {
                        written += done / frame
                    }
                }
                System.arraycopy(data, whole, data, 0, kept - whole)
                kept -= whole
            }
        } finally {
            track?.release()
        }
    }

    private val spare = ByteArray(1 shl 14)

    private fun open(channels: Int, rate: Int): AudioTrack? {
        if (channels !in 1..2 || rate !in 8000..192000) return null
        Log.line("sound: $channels channels at $rate Hz")
        val mask = if (channels == 1) AudioFormat.CHANNEL_OUT_MONO else AudioFormat.CHANNEL_OUT_STEREO
        return runCatching {
            val least = AudioTrack.getMinBufferSize(rate, mask, AudioFormat.ENCODING_PCM_16BIT)
            AudioTrack.Builder()
                .setAudioAttributes(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_MOVIE).build())
                .setAudioFormat(AudioFormat.Builder().setSampleRate(rate).setChannelMask(mask).setEncoding(AudioFormat.ENCODING_PCM_16BIT).build())
                .setPerformanceMode(AudioTrack.PERFORMANCE_MODE_LOW_LATENCY)
                .setBufferSizeInBytes(maxOf(least, rate * MAX_MS / 1000 * channels * 2))
                .build()
        }.onFailure { Log.line("sound: could not open the output: $it") }.getOrNull()
    }

    private companion object {
        /** Sound collected before playing starts, to ride out uneven arrival. */
        const val START_MS = 40
        /** More than this means the sound lags behind the picture, so some is skipped. */
        const val MAX_MS = 120
    }
}
