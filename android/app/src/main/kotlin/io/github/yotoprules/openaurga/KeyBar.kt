package io.github.yotoprules.openaurga

import android.annotation.SuppressLint
import android.graphics.Color
import android.view.Gravity
import android.view.HapticFeedbackConstants
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.HorizontalScrollView
import android.widget.LinearLayout
import android.widget.TextView

/** The keys that a phone's keyboard lacks, in a row above it. */
@SuppressLint("ViewConstructor")
class KeyBar(private val look: Look, private val keys: Keys, close: () -> Unit, paste: () -> Unit) : LinearLayout(look.context) {
    interface Keys {
        fun key(key: Int, down: Boolean)
        fun stroke(modifiers: Int, key: Int)
    }

    /** Modifiers that hold for the next key only. */
    private var held = 0
    private val holders = mutableMapOf<Int, TextView>()

    init {
        setBackgroundColor(look.p.side)
        gravity = Gravity.CENTER_VERTICAL
        val row = look.row()
        row.setPadding(look.dp(6), 0, look.dp(6), 0)
        for ((name, bit) in listOf(t("Ctrl") to Hid.CTRL, t("Shift") to Hid.SHIFT, t("Alt") to Hid.ALT)) {
            val v = key(name)
            v.contentDescription = t("{name} for the next key", "name" to name)
            v.setOnClickListener { hold(bit) }
            holders[bit] = v
            row.addView(v)
        }
        val win = key(t("Win"))
        win.setOnClickListener {
            it.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
            if (held and Hid.WIN != 0) hold(Hid.WIN) else tap(0, Hid.WIN)
        }
        win.setOnLongClickListener {
            hold(Hid.WIN)
            true
        }
        holders[Hid.WIN] = win
        row.addView(win)
        val plain = listOf(
            t("Esc") to Hid.ESC, t("Tab") to Hid.TAB, "←" to 0x50, "↑" to 0x52, "↓" to 0x51, "→" to 0x4f, t("Del") to Hid.DELETE,
            t("Home") to 0x4a, t("End") to 0x4d, t("PgUp") to 0x4b, t("PgDn") to 0x4e,
        ) + (0..11).map { "F${it + 1}" to Hid.F1 + it } +
            listOf(t("Ins") to 0x49, t("PrtSc") to 0x46, t("Pause") to 0x48, t("ScrLk") to 0x47, t("Caps") to 0x39, t("NumLk") to 0x53, t("Menu") to 0x65)
        for ((name, code) in plain) row.addView(key(name).also { repeating(it, code) })
        val scroll = HorizontalScrollView(context).apply {
            isHorizontalScrollBarEnabled = false
            isHorizontalFadingEdgeEnabled = true
            setFadingEdgeLength(look.dp(24))
            addView(row)
        }
        addView(look.icon(R.drawable.ic_paste, t("Paste text"), tap = paste), LayoutParams(look.dp(44), look.dp(48)))
        addView(scroll, LayoutParams(0, WRAP_CONTENT, 1f))
        addView(look.icon(R.drawable.ic_keyboard_hide, t("Hide the keyboard"), tap = close), LayoutParams(look.dp(48), look.dp(48)))
    }

    private fun key(name: String) = look.text(name, 14f, bold = true).apply {
        gravity = Gravity.CENTER
        minWidth = look.dp(44)
        minHeight = look.dp(38)
        setPadding(look.dp(10), 0, look.dp(10), 0)
        background = look.press(look.shape(look.p.card, 8, look.p.edge), 8)
        layoutParams = LayoutParams(WRAP_CONTENT, look.dp(38)).apply { setMargins(look.dp(3), look.dp(5), look.dp(3), look.dp(5)) }
    }

    /** Holds the key for as long as the finger stays, so the connected computer repeats it. */
    @SuppressLint("ClickableViewAccessibility")
    private fun repeating(v: TextView, code: Int) {
        var down = false
        val press = Runnable {
            down = true
            keys.key(code, true)
        }
        v.setOnClickListener { tap(code, 0) }
        v.setOnTouchListener { _, e ->
            when (e.actionMasked) {
                // Not at once, because the finger may be about to scroll the row.
                MotionEvent.ACTION_DOWN -> if (held == 0) v.postDelayed(press, 350)
                MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                    v.removeCallbacks(press)
                    if (down) {
                        down = false
                        keys.key(code, false)
                        v.isPressed = false
                        return@setOnTouchListener true
                    }
                }
            }
            false
        }
    }

    private fun tap(code: Int, modifiers: Int) {
        performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
        stroke(modifiers, code)
    }

    /** Sends a key together with the modifiers that are held. */
    fun stroke(modifiers: Int, code: Int) {
        keys.stroke(modifiers or held, code)
        if (held != 0) letGo()
    }

    private fun hold(bit: Int) {
        performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
        held = held xor bit
        mark()
    }

    fun letGo() {
        held = 0
        mark()
    }

    private fun mark() = holders.forEach { (bit, v) ->
        val on = held and bit != 0
        v.background = look.press(if (on) look.shape(look.p.accent, 8) else look.shape(look.p.card, 8, look.p.edge), 8)
        v.setTextColor(if (on) Color.WHITE else look.p.text)
        v.isSelected = on
    }
}

/** The round button over a full-screen picture. It can be dragged out of the way and fades while unused. */
@SuppressLint("ViewConstructor", "ClickableViewAccessibility")
class FloatingButton(look: Look, keyboard: () -> Unit, menu: () -> Unit) : LinearLayout(look.context) {
    /** Where the user put it, in parts of the room there is. */
    private var place = 0.98f to 0.5f
    private val fade = Runnable { animate().alpha(FAINT).setDuration(250).start() }
    private val slop = look.dp(8)
    private var from = 0f to 0f
    private var start = 0f to 0f
    private var dragging = false

    init {
        orientation = VERTICAL
        val round = look.shape(0xcc20202a.toInt(), 26, 0x66ffffff)
        background = round
        for (v in listOf(
            look.icon(R.drawable.ic_menu, t("Menu"), Color.WHITE) { wake(); menu() },
            look.icon(R.drawable.ic_keyboard, t("Keyboard"), Color.WHITE) { wake(); keyboard() },
        )) addView(v, LayoutParams(look.dp(48), look.dp(48)))
        alpha = FAINT
        wake()
    }

    fun wake() {
        removeCallbacks(fade)
        animate().cancel()
        alpha = 1f
        postDelayed(fade, 3000)
    }

    override fun onInterceptTouchEvent(e: MotionEvent): Boolean {
        when (e.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                wake()
                dragging = false
                from = e.rawX to e.rawY
                start = translationX to translationY
            }
            MotionEvent.ACTION_MOVE -> if (Math.hypot((e.rawX - from.first).toDouble(), (e.rawY - from.second).toDouble()) > slop) dragging = true
        }
        return dragging
    }

    override fun onTouchEvent(e: MotionEvent): Boolean {
        if (dragging && e.actionMasked == MotionEvent.ACTION_MOVE) {
            val (rx, ry) = room()
            translationX = (start.first + e.rawX - from.first).coerceIn(0f, rx)
            translationY = (start.second + e.rawY - from.second).coerceIn(0f, ry)
            place = translationX / rx to translationY / ry
            wake()
        }
        return true
    }

    private fun room(): Pair<Float, Float> {
        val p = parent as? View ?: return 1f to 1f
        return maxOf(p.width - width, 1).toFloat() to maxOf(p.height - height, 1).toFloat()
    }

    /** Puts it back in the same place of a room that may have changed. */
    fun settle() {
        val (rx, ry) = room()
        translationX = place.first * rx
        translationY = place.second * ry
    }

    override fun onLayout(changed: Boolean, l: Int, t: Int, r: Int, b: Int) {
        super.onLayout(changed, l, t, r, b)
        settle()
    }

    private companion object {
        const val FAINT = 0.3f
    }
}
