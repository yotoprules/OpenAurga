package io.github.yotoprules.openaurga

import android.annotation.SuppressLint
import android.app.AlertDialog
import android.content.ClipboardManager
import android.content.pm.ActivityInfo
import android.content.res.Configuration
import android.graphics.Bitmap
import android.graphics.Color
import android.os.Build
import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import android.os.SystemClock
import android.view.Gravity
import android.view.HapticFeedbackConstants
import android.view.InputDevice
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.PixelCopy
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.View
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.view.WindowInsets
import android.view.WindowInsetsController
import android.view.WindowManager
import android.widget.FrameLayout
import android.widget.LinearLayout
import java.nio.ByteBuffer
import kotlin.concurrent.thread
import kotlin.math.abs
import kotlin.math.hypot
import kotlin.math.min
import kotlin.math.roundToInt

/** The picture of the connected computer, with everything that controls it. */
@SuppressLint("ViewConstructor", "ClickableViewAccessibility")
class SessionScreen(
    private val activity: MainActivity,
    private val look: Look,
    private val store: Store,
    private val device: Device,
    private val session: Long,
    private val sound: SoundPlayer,
) : FrameLayout(activity), Gestures.Target, KeyBar.Keys, MenuPanel.Choices, Typing.Listener {
    private val main = Handler(Looper.getMainLooper())
    private val picture = Picture()
    private val surface = SurfaceView(activity)
    private val note = look.text("", 14f, Color.WHITE)
    private val keyBar = KeyBar(look, this, ::hideKeyboard, ::paste)
    private val typing = Typing(activity)
    private val floating = FloatingButton(look, ::toggleKeyboard, ::openMenu)
    private val bar = look.row()
    private val title = look.text(device.title, 17f, bold = true).apply { maxLines = 1 }
    private val status = look.text("", 12.5f, look.p.quiet).apply { maxLines = 1 }
    private val pad = FrameLayout(activity)
    private val hint = look.text("", 14f, look.p.quiet)
    private val buttons = LinearLayout(activity)
    private val body = LinearLayout(activity)
    private var panel: MenuPanel? = null
    private var edges: Edges? = null

    private var inputOn = store.input
    private var soundOn = store.sound
    private var quality = device.quality

    private var player: VideoPlayer? = null
    private val view = Viewport()
    private val gestures = Gestures(this, { after, what ->
        val r = Runnable { what() }
        main.postDelayed(r, after)
        return@Gestures { main.removeCallbacks(r) }
    }, resources.displayMetrics.density)

    /** Size of the pictures, and the part of them that holds the desktop. */
    private var size = 0 to 0
    private var desktop = intArrayOf(0, 0, 0, 0)

    /** The pointer's place on the desktop, in 0..1. */
    private var x = 0.5f
    private var y = 0.5f
    private var held = 0
    private var restX = 0f
    private var restY = 0f
    private var lastTouchReport = 0L

    private var connected = true
    private var signal = true
    private var full = false
    private var orientation = 0
    private var keyboardOpen = false
    private var explained = false

    init {
        // The picture, the keys and the pointer are the same in every language. Only the words turn around.
        layoutDirection = LAYOUT_DIRECTION_LTR
        for (v in listOf(note, bar, hint)) v.layoutDirection = resources.configuration.layoutDirection
        setBackgroundColor(Color.BLACK)
        sound.muted = !soundOn
        surface.holder.addCallback(object : SurfaceHolder.Callback {
            override fun surfaceCreated(h: SurfaceHolder) = startVideo()
            override fun surfaceChanged(h: SurfaceHolder, format: Int, w: Int, height: Int) {}
            override fun surfaceDestroyed(h: SurfaceHolder) = stopVideo()
        })
        // The surface's own size stays the same while the view is moved and stretched.
        surface.pivotX = 0f
        surface.pivotY = 0f
        picture.add(surface, MATCH_PARENT, MATCH_PARENT)
        note.apply {
            background = look.shape(0xd9000000.toInt(), 10)
            setPadding(look.dp(16), look.dp(9), look.dp(16), look.dp(9))
            visibility = GONE
            accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
        }
        picture.add(note, WRAP_CONTENT, WRAP_CONTENT, Gravity.TOP or Gravity.CENTER_HORIZONTAL)
        (note.layoutParams as LayoutParams).setMargins(look.dp(12), look.dp(12), look.dp(12), 0)
        picture.contentDescription = t("Picture of the connected computer")

        val words = look.column(title, status)
        bar.addView(words, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f))
        bar.addView(look.icon(R.drawable.ic_keyboard, t("Keyboard")) { toggleKeyboard() })
        bar.addView(look.icon(R.drawable.ic_full, t("Full screen")) { toggleFull() })
        bar.addView(look.icon(R.drawable.ic_menu, t("Menu")) { openMenu() })
        bar.setPaddingRelative(look.dp(16), look.dp(4), look.dp(4), look.dp(4))

        pad.background = look.shape(look.p.card, 16, look.p.edge)
        hint.gravity = Gravity.CENTER
        hint.setLineSpacing(0f, 1.35f)
        hint.setPadding(look.dp(16), look.dp(12), look.dp(16), look.dp(12))
        pad.add(hint, MATCH_PARENT, MATCH_PARENT)
        pad.contentDescription = t("Trackpad")
        for ((name, bit) in listOf(t("Left button") to Gestures.LEFT, t("Right button") to Gestures.RIGHT)) {
            val b = look.button(name) { click(bit) }
            b.setOnTouchListener { v, e ->
                when (e.actionMasked) {
                    MotionEvent.ACTION_DOWN -> { v.isPressed = true; press(bit, true) }
                    MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> { v.isPressed = false; press(bit, false) }
                }
                true
            }
            buttons.addView(b, LinearLayout.LayoutParams(0, look.dp(56), 1f).apply { setMargins(look.dp(4), look.dp(8), look.dp(4), 0) })
        }

        // The same fingers may touch both, such as one on the picture and one below it.
        picture.setOnTouchListener { v, e -> touched(v, e, onPicture = true) }
        pad.setOnTouchListener { v, e -> touched(v, e, onPicture = false) }
        picture.addOnLayoutChangeListener { _, l, t, r, b, ol, ot, or, ob -> if (r - l != or - ol || b - t != ob - ot) layoutPicture() }
        typing.listener = this
        add(typing, 1, 1)
        add(body, MATCH_PARENT, MATCH_PARENT)
        add(floating, WRAP_CONTENT, WRAP_CONTENT)
        setOnApplyWindowInsetsListener { _, insets ->
            edges = Edges(insets)
            arrange()
            insets
        }
        activity.window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        build(resources.configuration)
        logTouch()
        describeTouch()
    }

    // Layout, turning the device and full screen

    private val wide get() = resources.configuration.orientation == Configuration.ORIENTATION_LANDSCAPE
    private val tablet get() = resources.configuration.smallestScreenWidthDp >= 600

    /** Turned on its side, the device shows the picture alone. Upright, there is a trackpad below it. */
    fun turned(c: Configuration) {
        // Other changes, such as a keyboard that is plugged in, leave it as it is.
        if (c.orientation == orientation) return arrange()
        closeMenu()
        build(c)
    }

    private fun build(c: Configuration) {
        orientation = c.orientation
        setFull(orientation == Configuration.ORIENTATION_LANDSCAPE)
    }

    private fun toggleFull() {
        if (tablet || activity.isInMultiWindowMode) return setFull(!full)
        // Turning the picture is what makes it full on a phone.
        activity.turnTo(if (full) ActivityInfo.SCREEN_ORIENTATION_SENSOR_PORTRAIT else ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE)
    }

    private fun setFull(on: Boolean) {
        val changed = full != on || body.childCount == 0
        full = on
        activity.showBars(!on)
        if (changed) {
            // The surface stays in one parent, because taking it out would stop the video.
            if (body.childCount == 0) {
                body.addView(bar, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT))
                body.addView(picture, LinearLayout.LayoutParams(MATCH_PARENT, 0, 1f))
                body.addView(pad, LinearLayout.LayoutParams(MATCH_PARENT, 0, 1f))
                body.addView(buttons, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT))
                body.addView(keyBar, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT))
                body.orientation = LinearLayout.VERTICAL
            }
            view.reset()
        }
        setBackgroundColor(if (on) Color.BLACK else look.p.page)
        arrange()
    }

    /** Gives every part its place, for the current shape of the window and keyboard. */
    private fun arrange() {
        val e = edges
        val open = (e?.keyboard ?: 0) > 0
        if (open != keyboardOpen) {
            keyboardOpen = open
            keyboardChanged()
        }
        val bars = e?.bars
        val bottom = maxOf(e?.keyboard ?: 0, if (full) 0 else bars?.bottom ?: 0)
        val upright = !full && !wide
        bar.visibility = if (full) GONE else VISIBLE
        pad.visibility = if (upright && inputOn) VISIBLE else GONE
        buttons.visibility = if (upright && inputOn && !keyboardOpen && store.touch.ordinal <= Touch.DIRECT.ordinal) VISIBLE else GONE
        keyBar.visibility = if (keyboardOpen) VISIBLE else GONE
        floating.visibility = if (full && store.floating && !keyboardOpen) VISIBLE else GONE
        // In full screen the keyboard goes over the picture, which then follows the pointer.
        body.setPadding(if (full) 0 else bars?.left ?: 0, if (full) 0 else bars?.top ?: 0, if (full) 0 else bars?.right ?: 0, if (full) 0 else bottom)
        val p = picture.layoutParams as LinearLayout.LayoutParams
        if (upright && inputOn) {
            p.weight = 0f
            // As wide as the screen, but never so tall that no trackpad is left.
            val w = resources.displayMetrics.widthPixels
            p.height = min((w / aspect()).roundToInt(), (resources.displayMetrics.heightPixels * if (keyboardOpen) 0.3f else 0.5f).toInt())
        } else {
            p.weight = 1f
            p.height = 0
        }
        picture.layoutParams = p
        for (v in listOf(pad, buttons)) {
            (v.layoutParams as LinearLayout.LayoutParams).setMargins(look.dp(12), if (v === pad) look.dp(12) else 0, look.dp(12), if (v === buttons || buttons.visibility == GONE) look.dp(12) else 0)
        }
        moveKeyBar()
        panel?.let { m -> e?.let { m.edges(it, wide) } }
        body.requestLayout()
        layoutPicture()
        floating.post { floating.settle() }
    }

    private fun keyboardChanged() {
        placed = false
        if (keyboardOpen) {
            zoomedBefore = view.zoom > 1
            if (inputOn && !store.relative && store.touch != Touch.TRACKPAD && !explained) {
                explained = true
                say(t("Move the picture with one finger. A tap still goes to the computer."))
            }
        } else if (asTouchscreen && !zoomedBefore) {
            // In these modes, fingers couldn't bring it back to its normal size.
            view.reset()
        }
    }

    /** In full screen the row of keys lies over the picture, right above the keyboard. */
    private fun moveKeyBar() {
        val over = full
        val inside = keyBar.parent === body
        if (over == inside) {
            (keyBar.parent as? android.view.ViewGroup)?.removeView(keyBar)
            if (over) add(keyBar, MATCH_PARENT, WRAP_CONTENT, Gravity.BOTTOM) else body.addView(keyBar, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT))
        }
        if (over) (keyBar.layoutParams as LayoutParams).bottomMargin = edges?.keyboard ?: 0
        val e = edges?.bars
        if (over && e != null) keyBar.setPadding(e.left, 0, e.right, 0) else keyBar.setPadding(0, 0, 0, 0)
    }

    private fun aspect(): Float {
        val (name, chosen) = Store.SHAPES[store.shape]
        val (_, _, w, h) = desktop
        return if (chosen > 0f && name.isNotEmpty()) chosen else if (w > 0 && h > 0) w.toFloat() / h else 16 / 9f
    }

    /** Stretches the surface so that the desktop, without black bars, fills its place. */
    private fun layoutPicture() {
        val (pw, ph) = picture.width to picture.height
        if (pw == 0 || ph == 0) return
        val covered = if (full && keyboardOpen) (edges?.keyboard ?: 0) + look.dp(48) else 0
        view.shape(aspect())
        view.area(pw, ph, ph - covered)
        if (keyboardOpen && !placed) view.follow(x, y)
        moveSurface()
    }

    private fun moveSurface() {
        val (w, h) = size
        val (dx, dy, dw, dh) = desktop
        if (w == 0 || dw == 0 || dh == 0 || picture.width == 0) return
        val (sx, sy) = view.w / dw to view.h / dh
        surface.scaleX = sx * w / picture.width
        surface.scaleY = sy * h / picture.height
        surface.translationX = view.x - dx * sx
        surface.translationY = view.y - dy * sy
    }

    // Video

    private fun startVideo() {
        if (player != null) return
        player = VideoPlayer(session, surface.holder.surface, store.softwareVideo) { w, h ->
            main.post {
                if (size != w to h) {
                    size = w to h
                    desktop = intArrayOf(0, 0, w, h)
                    Native.forgetBars()
                    if (full) layoutPicture() else arrange()
                }
            }
        }
        bars.start()
    }

    private fun stopVideo() {
        bars.stop()
        player?.stop()
        player = null
    }

    /** Looks for black bars now and then, on its own thread. */
    private val bars = object {
        private var worker: HandlerThread? = null
        private var handler: Handler? = null
        private var bitmap: Bitmap? = null
        private var pixels: ByteBuffer? = null
        private var steady = 0

        fun start() {
            val t = HandlerThread("bars").also { it.start() }
            worker = t
            handler = Handler(t.looper)
            steady = 0
            handler?.postDelayed(::look, 300)
        }

        fun stop() {
            handler?.removeCallbacksAndMessages(null)
            worker?.quit()
            worker?.join()
            worker = null
            handler = null
        }

        private fun again() {
            // Bars settle after ten looks in a row that agree. After that there is less of a hurry.
            handler?.postDelayed(::look, if (steady < 30) 100 else 300)
        }

        private fun look() {
            val (w, h) = size
            if (!store.cutBars || w == 0 || !surface.holder.surface.isValid) {
                Native.forgetBars()
                found(intArrayOf(0, 0, w, h), w to h)
                return again()
            }
            val b = bitmap?.takeIf { it.width == w && it.height == h } ?: Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888).also { bitmap = it }
            val h2 = handler ?: return
            try {
                PixelCopy.request(surface, b, { result ->
                    if (result == PixelCopy.SUCCESS) read(b, w, h)
                    again()
                }, h2)
            } catch (_: IllegalArgumentException) {
                // The surface went away a moment ago.
                again()
            }
        }

        private fun read(b: Bitmap, w: Int, h: Int) {
            val p = pixels?.takeIf { it.capacity() >= b.byteCount } ?: ByteBuffer.allocateDirect(b.byteCount).also { pixels = it }
            p.rewind()
            b.copyPixelsToBuffer(p)
            val a = Native.findBars(p, w, h)
            steady++
            found(IntArray(4) { (a shr (48 - 16 * it) and 0xffff).toInt() }, w to h)
        }

        private var latest = intArrayOf()

        private fun found(a: IntArray, of: Pair<Int, Int>) {
            if (a.contentEquals(latest) || a[2] == 0) return
            latest = a
            steady = 0
            Log.line("video: desktop area ${a.toList()} of $of")
            main.post {
                if (size == of) {
                    desktop = a
                    if (full) layoutPicture() else arrange()
                }
            }
        }
    }

    // News from the session

    fun connected(on: Boolean) {
        connected = on
        if (!on) letGo()
        showNote()
    }

    fun signal(on: Boolean) {
        signal = on
        showNote()
    }

    private var passing: String? = null
    private val pass = Runnable {
        passing = null
        showNote()
    }

    /** Shows a message over the picture for a few seconds. */
    fun say(text: String) {
        passing = text
        main.removeCallbacks(pass)
        main.postDelayed(pass, 4000)
        showNote()
    }

    private fun showNote() {
        val text = when {
            !connected -> t("Connection lost. Reconnecting...")
            pressing != null -> t("Pressing {key} over and over. Touch the picture to stop.", "key" to pressing?.first)
            !signal -> t("No picture from the connected computer")
            else -> passing
        }
        note.text = text
        note.visibility = if (text == null) GONE else VISIBLE
    }

    private var before = 0L to 0L
    private var second = 0
    private var logged = LongArray(3)

    fun stats(fields: List<Long>) {
        val p = player ?: return
        val (frames, lost, network, input) = fields
        val now = p.shown.get() to p.decodeTime.get()
        val fps = (now.first - before.first).coerceAtLeast(0)
        val decode = if (fps > 0) (now.second - before.second) / fps / 1000.0 else 0.0
        before = now
        status.text = t("{width} x {height}   {fps} fps   network {delay} ms", "width" to size.first, "height" to size.second, "fps" to fps, "delay" to network / 1000)
        if (second++ % 10 == 0) {
            Log.line("received $frames, showed ${now.first}, $fps fps, decoding %.1f ms, network %.1f ms, input %.1f ms, lost $lost, repeated ${fields[4]}, rebuilt ${fields[5]}, reconnects ${fields[6]}"
                .format(java.util.Locale.US, decode, network / 1000.0, input / 1000.0))
        }
    }

    // Pointer and touch

    private fun touched(v: View, e: MotionEvent, onPicture: Boolean): Boolean {
        if (panel != null) return true
        if (e.actionMasked == MotionEvent.ACTION_DOWN) {
            stopping = pressing != null
            stopPressing()
            moving = onPicture && keyboardOpen && inputOn && !store.relative && store.touch != Touch.TRACKPAD
        }
        // The touch that ends the pressing does nothing else.
        if (stopping) return true
        val tool = e.getToolType(0)
        if (onPicture && (tool == MotionEvent.TOOL_TYPE_MOUSE || e.isFromSource(InputDevice.SOURCE_MOUSE) && tool != MotionEvent.TOOL_TYPE_FINGER)) {
            return realMouse(e)
        }
        if (onPicture && (tool == MotionEvent.TOOL_TYPE_STYLUS || tool == MotionEvent.TOOL_TYPE_ERASER) && store.touch.ordinal <= Touch.DIRECT.ordinal) {
            return pen(e)
        }
        if (onPicture && inputOn && !moving && store.touch.ordinal > Touch.DIRECT.ordinal) sendTouch(e)
        touchOnPicture = onPicture
        if (e.actionMasked == MotionEvent.ACTION_CANCEL) {
            gestures.cancel()
            return true
        }
        val left = if (e.actionMasked == MotionEvent.ACTION_UP) 0 else if (e.actionMasked == MotionEvent.ACTION_POINTER_UP) e.actionIndex else -1
        val fingers = (0 until e.pointerCount).filter { it != left }.map { Gestures.Finger(e.getPointerId(it), e.getX(it), e.getY(it)) }
        gestures.touch(if (e.actionMasked == MotionEvent.ACTION_UP) emptyList() else fingers, e.eventTime)
        return true
    }

    private var touchOnPicture = true
    private val asTouchscreen get() = touchOnPicture && store.touch.ordinal > Touch.DIRECT.ordinal

    override val controls get() = inputOn && !moving

    /**
     * While the keyboard is open, fingers move the picture in the modes in which they otherwise touch the
     * computer, because the keyboard leaves little room for it. A tap still gets through.
     */
    private var moving = false
    /** The user has moved the picture since the keyboard opened, so it no longer goes to the pointer by itself. */
    private var placed = false
    private var zoomedBefore = false
    private var tapAt = 0f to 0f

    override fun tapped() {
        if (!moving || !inputOn) return
        val (atX, atY) = tapAt
        place(atX, atY)
        if (store.touch == Touch.DIRECT) {
            send()
            return click(Gestures.LEFT)
        }
        val at = view.toDesktop(atX, atY)
        reportTouch(listOf(0 to at), SystemClock.uptimeMillis()) { true }
        main.postDelayed({ reportTouch(listOf(0 to at), SystemClock.uptimeMillis()) { false } }, 50)
    }

    // Keys that are pressed over and over, for getting into the BIOS

    private var pressing: Triple<String, Int, Int>? = null
    private var pressed = false
    private var stopping = false
    private val pressAgain = object : Runnable {
        override fun run() {
            val (_, m, k) = pressing ?: return
            pressed = !pressed
            keys(m, k, pressed)
            main.postDelayed(this, 100)
        }
    }

    private fun keys(modifiers: Int, key: Int, down: Boolean) {
        for (bit in 0..7) if (modifiers shr bit and 1 != 0) Native.key(session, 0xe0 + bit, down)
        if (key != 0) Native.key(session, key, down)
    }

    override fun press(name: String, modifiers: Int, key: Int) {
        stopPressing()
        pressing = Triple(name, modifiers, key)
        pressed = false
        pressAgain.run()
        showNote()
    }

    private fun stopPressing() {
        val (_, m, k) = pressing ?: return
        pressing = null
        main.removeCallbacks(pressAgain)
        if (pressed) keys(m, k, false)
        showNote()
    }

    override fun touched(x: Float, y: Float) {
        tapAt = x to y
        if (moving) return
        if (inputOn && touchOnPicture && store.touch == Touch.DIRECT && !store.relative) place(x, y)
    }

    override fun moved(x: Float, y: Float, dx: Float, dy: Float, seconds: Float) {
        if (asTouchscreen) return
        if (touchOnPicture && store.touch == Touch.DIRECT && !store.relative) {
            place(x, y)
            return send()
        }
        // Slow movements are for aiming, and fast ones for getting across the screen.
        val dp = hypot(dx, dy) / resources.displayMetrics.density / seconds
        val speed = store.speed / 100f * (1 + ((dp - 250) / 900).coerceIn(0f, 1.6f))
        if (store.relative) {
            val scale = if (view.w > 0) desktop[2] / view.w else 1f
            restX += dx * speed * scale
            restY += dy * speed * scale
            val (mx, my) = restX.toInt() to restY.toInt()
            restX -= mx
            restY -= my
            if (mx != 0 || my != 0) Native.mouseMove(session, held, mx, my, 0)
            return
        }
        // The desktop is small on an upright phone, so the pointer follows the size it has in full screen.
        val w = if (touchOnPicture) view.w else view.w * 1.3f
        this.x = (this.x + dx * speed / w).coerceIn(0f, 1f)
        this.y = (this.y + dy * speed / w * aspect()).coerceIn(0f, 1f)
        view.follow(this.x, this.y)
        moveSurface()
        send()
    }

    /** Puts the pointer where this point of the picture is. */
    private fun place(atX: Float, atY: Float) {
        val (px, py) = view.toDesktop(atX, atY)
        x = px.coerceIn(0f, 1f)
        y = py.coerceIn(0f, 1f)
    }

    private fun send(wheel: Int = 0) {
        if (!inputOn) return
        if (store.relative) {
            Native.mouseMove(session, held, 0, 0, wheel)
        } else {
            Native.mouse(session, held, (x * 32767).roundToInt(), (y * 32767).roundToInt(), wheel)
        }
    }

    private fun press(bit: Int, down: Boolean) {
        held = if (down) held or bit else held and bit.inv()
        send()
    }

    override fun click(button: Int) {
        if (asTouchscreen) return
        press(button, true)
        press(button, false)
    }

    override fun hold(down: Boolean) {
        if (asTouchscreen) return
        if (down) performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
        press(Gestures.LEFT, down)
    }

    override fun scroll(steps: Int) {
        if (!asTouchscreen) send(steps)
    }

    override fun zoom(factor: Float, x: Float, y: Float) {
        if (asTouchscreen && inputOn && !moving) return
        placed = true
        // On the trackpad there is no point below the fingers, so it zooms towards the pointer.
        if (touchOnPicture) view.zoomBy(factor, x, y) else view.zoomBy(factor, view.x + this.x * view.w, view.y + this.y * view.h)
        moveSurface()
    }

    override fun pan(dx: Float, dy: Float) {
        if (asTouchscreen && inputOn && !moving) return
        placed = true
        view.pan(dx, dy)
        moveSurface()
    }

    override fun keyboard() = toggleKeyboard()

    override fun menu() = openMenu()

    /** Passes fingers on as those of a touchscreen that is plugged into the computer. */
    private fun sendTouch(e: MotionEvent) {
        val action = e.actionMasked
        if (action == MotionEvent.ACTION_MOVE && e.eventTime - lastTouchReport < 12) return
        lastTouchReport = e.eventTime
        val gone = when (action) {
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> -2
            MotionEvent.ACTION_POINTER_UP -> e.actionIndex
            else -> -1
        }
        // Where the picture goes when the keyboard opens.
        place(e.x, e.y)
        val all = (0 until min(e.pointerCount, 4)).map { e.getPointerId(it) to view.toDesktop(e.getX(it), e.getY(it)) }
        reportTouch(all, e.eventTime) { gone != -2 && gone != it }
    }

    /** Fingers by their number and place on the desktop. */
    private fun reportTouch(all: List<Pair<Int, Pair<Float, Float>>>, time: Long, isDown: (Int) -> Boolean) {
        val fingers = all.mapIndexed { i, (id, at) ->
            val (x, y) = at.first.coerceIn(0f, 1f) to at.second.coerceIn(0f, 1f)
            if (store.touch == Touch.WINDOWS) {
                val (left, top, w, h) = desktop
                TouchReports.Finger(id, TouchReports.withBars(x, left, w, size.first), TouchReports.withBars(y, top, h, size.second), isDown(i))
            } else {
                TouchReports.Finger(id, x, y, isDown(i))
            }
        }
        val reports = if (store.touch == Touch.WINDOWS) TouchReports.windows(fingers, time) else listOf(TouchReports.single(fingers.first()))
        reports.forEach { Native.report(session, it) }
    }

    /** A pen points directly. Touching with it holds the left button, or the right one with its own button. */
    private fun pen(e: MotionEvent): Boolean {
        place(e.x, e.y)
        when (e.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                send()
                press(if (e.buttonState and MotionEvent.BUTTON_STYLUS_PRIMARY != 0) Gestures.RIGHT else Gestures.LEFT, true)
            }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                held = 0
                send()
            }
            else -> send()
        }
        return true
    }

    /** A mouse that is connected to the phone or tablet. */
    private fun realMouse(e: MotionEvent): Boolean {
        val state = e.buttonState
        if (state and MotionEvent.BUTTON_SECONDARY != 0 && e.metaState and KeyEvent.META_CTRL_ON != 0) {
            Native.releaseKeys(session)
            openMenu()
            return true
        }
        var now = 0
        if (state and MotionEvent.BUTTON_PRIMARY != 0) now = now or 1
        if (state and MotionEvent.BUTTON_SECONDARY != 0) now = now or 2
        if (state and MotionEvent.BUTTON_TERTIARY != 0) now = now or 4
        val wheel = if (e.actionMasked == MotionEvent.ACTION_SCROLL) e.getAxisValue(MotionEvent.AXIS_VSCROLL) else 0f
        val oldX = x
        val oldY = y
        place(e.x, e.y)
        if (store.relative) {
            // Without a hold on the pointer, movements end at the edge of the screen.
            val (mx, my) = ((x - oldX) * desktop[2]).roundToInt() to ((y - oldY) * desktop[3]).roundToInt()
            held = now
            if (inputOn) Native.mouseMove(session, held, mx, my, wheel.roundToInt())
            return true
        }
        val steps = if (wheel == 0f) 0 else if (abs(wheel) < 1) if (wheel > 0) 1 else -1 else wheel.roundToInt()
        held = now
        send(steps)
        return true
    }

    private inner class Picture : FrameLayout(activity) {
        init {
            setBackgroundColor(Color.TRANSPARENT)
        }

        override fun onGenericMotionEvent(e: MotionEvent) =
            if (e.isFromSource(InputDevice.SOURCE_MOUSE) && panel == null) realMouse(e) else super.onGenericMotionEvent(e)
    }

    private fun letGo() {
        stopPressing()
        keyBar.letGo()
        Native.releaseKeys(session)
        if (held != 0) {
            held = 0
            send()
        }
    }

    // Keyboard

    private fun toggleKeyboard() {
        if (!inputOn) return say(t("Input is off. Choose a kind of touch in the menu first."))
        if (keyboardOpen) hideKeyboard() else typing.show()
    }

    private fun hideKeyboard() {
        keyBar.letGo()
        typing.hide()
    }

    override fun typed(text: String) {
        stopPressing()
        if (!inputOn) return
        var missing = false
        text.codePoints().forEach { c ->
            val s = Native.strokeFor(c)
            if (s < 0) missing = true else keyBar.stroke(s shr 8, s and 0xff)
        }
        if (missing) say(t("The AURGA can only type plain English characters."))
    }

    override fun deleted(count: Int) = repeat(min(count, 200)) { if (inputOn) keyBar.stroke(0, Hid.BACKSPACE) }

    override fun key(e: KeyEvent): Boolean {
        val key = Hid.of(e) ?: return false
        stopPressing()
        if (inputOn && (e.action == KeyEvent.ACTION_UP || e.repeatCount == 0)) Native.key(session, key, e.action == KeyEvent.ACTION_DOWN)
        return true
    }

    override fun key(key: Int, down: Boolean) {
        if (inputOn) Native.key(session, key, down)
    }

    override fun stroke(modifiers: Int, key: Int) {
        if (inputOn) Native.stroke(session, modifiers, key)
    }

    override fun paste() {
        val clip = activity.getSystemService(ClipboardManager::class.java).primaryClip
        val text = clip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(activity)?.toString()
        if (text.isNullOrEmpty()) return say(t("There's no text on the clipboard."))
        when (val left = Native.paste(session, text)) {
            0 -> say(t("Pasted."))
            1 -> say(t("The AURGA can't type 1 of the characters."))
            else -> say(t("The AURGA can't type {n} of the characters.", "n" to left))
        }
    }

    // Menu

    private fun openMenu() {
        if (panel != null) return
        letGo()
        hideKeyboard()
        val now = MenuPanel.Now(device.title, status.text.toString(), full, wide, device.canWake, store, soundOn, inputOn, quality, view.zoom > 1)
        val m = MenuPanel(look, this, now)
        panel = m
        add(m, MATCH_PARENT, MATCH_PARENT)
        edges?.let { m.edges(it, wide) }
    }

    private fun closeMenu(): Boolean {
        val m = panel ?: return false
        panel = null
        removeView(m)
        return true
    }

    /** The back button or gesture. */
    fun back() {
        if (!closeMenu()) if (keyboardOpen) hideKeyboard() else openMenu()
    }

    val menuOpen get() = panel != null

    override fun close() {
        closeMenu()
    }

    override fun full() = toggleFull()

    override fun sound(on: Boolean) {
        soundOn = on
        sound.muted = !on
        options()
        closeMenu()
        say(if (on) t("Sound is on") else t("Sound is off"))
    }

    override fun input(on: Boolean) {
        letGo()
        inputOn = on
        options()
    }

    override fun quality(q: Int) {
        quality = q
        device.quality = q
        store.save()
        options()
    }

    private fun options() = Native.setOptions(session, soundOn, inputOn, quality)

    override fun changed() {
        store.save()
        logTouch()
        describeTouch()
        arrange()
    }

    private fun logTouch() = Log.line("touch: ${store.touch}, relative mouse: ${store.relative}")

    private fun describeTouch() {
        hint.text = if (store.touch.ordinal > Touch.DIRECT.ordinal) {
            t("Trackpad") + "\n\n" + t("Touches on the picture go to the computer as they are.\nWhile the keyboard is open, they move the picture.\nTap with 3 fingers for the menu.")
        } else {
            t("Tap to click, with 2 fingers to right-click\nMove 2 fingers to scroll, pinch to zoom\nHold, then move to drag\nTap twice with 2 fingers for the keyboard\nTap with 3 fingers for the menu")
        }
    }

    override fun resetZoom() {
        view.reset()
        moveSurface()
    }

    override fun wake() {
        val (ip, id) = device.ip to device.id
        thread {
            val problem = Native.wake(ip, id, "")
            main.post { say(if (problem == null) t("Asked your AURGA to wake the computer.") else t("Couldn't send the wake request: {reason}.", "reason" to problem)) }
        }
    }

    override fun restart() {
        AlertDialog.Builder(activity)
            .setTitle(t("Restart AURGA"))
            .setMessage(t("Restart your AURGA? The picture stops for a while, then comes back by itself."))
            .setPositiveButton(t("Restart")) { _, _ ->
                Log.line("restarting the AURGA")
                Native.restartDevice(session)
            }
            .setNegativeButton(t("Cancel"), null)
            .show()
    }

    override fun disconnect() = activity.disconnect()

    /** Call before taking the screen away. */
    fun end() {
        letGo()
        typing.hide()
        main.removeCallbacksAndMessages(null)
        stopVideo()
        activity.window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
    }
}

/** Reports of the two touchscreens that the AURGA can pretend to be. */
object TouchReports {
    class Finger(val id: Int, val x: Float, val y: Float, val down: Boolean)

    /**
     * A place on the desktop, in 0..1, as a place on the whole screen, whose black bars aren't shown.
     * Windows takes a touchscreen to cover those too, while a mouse only covers the desktop.
     */
    fun withBars(at: Float, start: Int, length: Int, whole: Int) = if (whole > 0) (start + at * length) / whole else at

    private fun ByteArray.put(at: Int, value: Int) {
        this[at] = value.toByte()
        this[at + 1] = (value shr 8).toByte()
    }

    /** Up to four fingers. The last one to leave is followed by an empty report, as from the official app. */
    fun windows(fingers: List<Finger>, time: Long): List<ByteArray> {
        fun empty() = ByteArray(69).also {
            it[0] = 3
            it[1] = 4
            it.put(66, (time * 10).toInt())
        }
        val report = empty()
        fingers.take(4).forEachIndexed { i, f ->
            val at = 2 + i * 16
            report[at] = if (f.down) 1 else 0
            report[at + 1] = (f.id + 64).toByte()
            for (o in intArrayOf(2, 4)) report.put(at + o, (f.x * 4095).toInt())
            for (o in intArrayOf(6, 8)) report.put(at + o, (f.y * 4095).toInt())
            for (o in intArrayOf(10, 12)) report.put(at + o, 40)
        }
        report[68] = min(fingers.size, 4).toByte()
        return if (fingers.any { it.down }) listOf(report) else listOf(report, empty())
    }

    fun single(f: Finger) = ByteArray(13).also {
        it[0] = 3
        it[1] = 16
        if (f.down) {
            it[2] = 33
            it.put(3, (f.x * 21240).toInt())
            it.put(5, (f.y * 15980).toInt())
            it[8] = 8
        }
    }
}
