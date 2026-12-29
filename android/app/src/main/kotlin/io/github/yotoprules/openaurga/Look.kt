package io.github.yotoprules.openaurga

import android.annotation.SuppressLint
import android.content.Context
import android.content.res.ColorStateList
import android.content.res.Configuration
import android.graphics.Color
import android.graphics.Rect
import android.graphics.Typeface
import android.graphics.drawable.Drawable
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.RippleDrawable
import android.graphics.drawable.StateListDrawable
import android.os.Build
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.view.WindowInsets
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.RadioButton
import android.widget.Switch
import android.widget.TextView
import kotlin.math.max

/** Colours, the same as in `crates/openaurga-ui/src/look.rs`. */
class Palette(
    val page: Int, val side: Int, val card: Int, val edge: Int, val text: Int, val quiet: Int,
    val accent: Int, val accentText: Int, val tint: Int, val good: Int, val bad: Int,
) {
    companion object {
        private fun c(rgb: Int) = rgb or (0xff shl 24)
        val LIGHT = Palette(
            c(0xf7f7fa), c(0xeeeef4), Color.WHITE, c(0xdcdce6), c(0x1c1c28), c(0x5e5e70),
            c(0x4a52c8), c(0x4249b8), c(0xe3e5f8), c(0x1b7a43), c(0xb3262e),
        )
        val DARK = Palette(
            c(0x18181f), c(0x121218), c(0x22222c), c(0x363644), c(0xececf3), c(0xa3a3b5),
            c(0x5a63d8), c(0xa9b0ff), c(0x2d2f50), c(0x5fd08c), c(0xff8c90),
        )
    }
}

/** Makes the views that all screens are built from. */
class Look(val context: Context, val dark: Boolean) {
    /** Whether the user's language is written from right to left. The pages are then the other way around. */
    val mirrored = context.resources.configuration.layoutDirection == View.LAYOUT_DIRECTION_RTL
    val p = if (dark) Palette.DARK else Palette.LIGHT
    private val density = context.resources.displayMetrics.density

    fun dp(n: Int) = (n * density + 0.5f).toInt()

    fun shape(color: Int, radius: Int, edge: Int? = null) = GradientDrawable().apply {
        setColor(color)
        cornerRadius = dp(radius).toFloat()
        if (edge != null) setStroke(max(dp(1), 1), edge)
    }

    /** Shows that it is touched. */
    fun press(under: Drawable?, radius: Int): Drawable =
        RippleDrawable(ColorStateList.valueOf(p.accentText and 0xffffff or 0x33000000), under, shape(Color.WHITE, radius))

    @SuppressLint("RtlHardcoded")
    fun text(text: CharSequence, size: Float = 15f, color: Int = p.text, bold: Boolean = false) = TextView(context).apply {
        this.text = text
        textSize = size
        setTextColor(color)
        if (bold) typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
        // START would put a text without Arabic letters, such as the name of a device, on the left.
        if (mirrored) gravity = Gravity.RIGHT
    }

    fun heading(text: String) = text(text, 24f, bold = true).apply { if (Build.VERSION.SDK_INT >= 28) isAccessibilityHeading = true }

    fun button(text: String, main: Boolean = false, tap: () -> Unit) =
        text(text, 15f, if (main) Color.WHITE else p.text, bold = true).apply {
            gravity = Gravity.CENTER
            minHeight = dp(44)
            minWidth = dp(64)
            setPadding(dp(18), dp(8), dp(18), dp(8))
            background = press(if (main) shape(p.accent, 10) else shape(p.card, 10, p.edge), 10)
            accessibilityDelegate = AsButton
            setOnClickListener { tap() }
        }

    fun icon(image: Int, name: String, color: Int = p.text, tap: () -> Unit) = ImageView(context).apply {
        setImageResource(image)
        imageTintList = ColorStateList.valueOf(color)
        scaleType = ImageView.ScaleType.CENTER
        contentDescription = name
        minimumWidth = dp(48)
        minimumHeight = dp(48)
        background = press(null, 24)
        accessibilityDelegate = AsButton
        setOnClickListener { tap() }
    }

    fun column(vararg views: View) = LinearLayout(context).apply {
        orientation = LinearLayout.VERTICAL
        views.forEach { addView(it, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT)) }
    }

    fun row(vararg views: View) = LinearLayout(context).apply {
        gravity = Gravity.CENTER_VERTICAL
        views.forEach { addView(it, LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT)) }
    }

    fun card(vararg views: View) = column(*views).apply {
        background = shape(p.card, 14, p.edge)
        setPadding(dp(16), dp(14), dp(16), dp(14))
    }

    /** A title and a quiet line below it, with something to the right of them. */
    fun setting(title: String, about: String, end: View? = null) = row().apply {
        minimumHeight = dp(52)
        val words = column(text(title))
        if (about.isNotEmpty()) words.addView(text(about, 13f, p.quiet))
        words.setPaddingRelative(0, dp(6), dp(12), dp(6))
        addView(words, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f))
        if (end != null) addView(end)
    }

    fun switch(title: String, about: String, on: Boolean, change: (Boolean) -> Unit): View {
        @Suppress("UseSwitchCompatOrMaterialCode")
        val s = Switch(context).apply {
            isChecked = on
            contentDescription = title
            setOnCheckedChangeListener { _, now -> change(now) }
        }
        return setting(title, about, s).apply { setOnClickListener { s.toggle() } }
    }

    /** A list of which one can be chosen. */
    fun choice(names: List<Pair<String, String>>, chosen: Int, change: (Int) -> Unit): LinearLayout {
        val list = column()
        val buttons = names.map { RadioButton(context) }
        fun mark(i: Int) = buttons.forEachIndexed { n, b -> b.isChecked = n == i }
        names.forEachIndexed { i, (name, about) ->
            val b = buttons[i].apply {
                isClickable = false
                contentDescription = name
            }
            list.addView(setting(name, about, b).apply {
                setOnClickListener {
                    mark(i)
                    change(i)
                }
            })
        }
        mark(chosen)
        return list
    }

    fun section(title: String, vararg views: View) = titled(title, card(*views))

    fun titled(title: String, card: View) = column(text(title, 14f, p.accentText, bold = true).apply { setPaddingRelative(dp(4), dp(18), 0, dp(8)) }, card)

    /** The part of the backgrounds that shows which of several is chosen. */
    fun chosen(radius: Int) = StateListDrawable().apply { addState(intArrayOf(android.R.attr.state_selected), shape(p.tint, radius)) }

    fun gap(height: Int): View = object : View(context) {
        // A plain view would take all the room there is.
        override fun onMeasure(w: Int, h: Int) = setMeasuredDimension(MeasureSpec.getSize(w), dp(height))
    }

    /** Has a screen reader call something a button. */
    private object AsButton : View.AccessibilityDelegate() {
        override fun onInitializeAccessibilityNodeInfo(host: View, info: android.view.accessibility.AccessibilityNodeInfo) {
            super.onInitializeAccessibilityNodeInfo(host, info)
            info.className = "android.widget.Button"
        }
    }

    companion object {
        fun isDark(theme: Theme, c: Configuration) = when (theme) {
            Theme.DARK -> true
            Theme.LIGHT -> false
            Theme.SYSTEM -> c.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES
        }
    }
}

/** Lays its views out like words, on as many lines as they need. */
class Flow(context: Context, private val gap: Int) : ViewGroup(context) {
    private fun place(width: Int, put: ((View, Int, Int) -> Unit)?): Int {
        var (x, y, line) = Triple(0, 0, 0)
        for (i in 0 until childCount) {
            val v = getChildAt(i)
            if (x > 0 && x + v.measuredWidth > width) {
                x = 0
                y += line + gap
                line = 0
            }
            put?.invoke(v, x, y)
            x += v.measuredWidth + gap
            line = max(line, v.measuredHeight)
        }
        return y + line
    }

    override fun onMeasure(w: Int, h: Int) {
        val width = MeasureSpec.getSize(w)
        for (i in 0 until childCount) {
            getChildAt(i).measure(MeasureSpec.makeMeasureSpec(width, MeasureSpec.AT_MOST), MeasureSpec.UNSPECIFIED)
        }
        setMeasuredDimension(width, place(width, null))
    }

    override fun onLayout(changed: Boolean, l: Int, t: Int, r: Int, b: Int) {
        place(r - l) { v, x, y ->
            val left = if (layoutDirection == LAYOUT_DIRECTION_RTL) r - l - x - v.measuredWidth else x
            v.layout(left, y, left + v.measuredWidth, y + v.measuredHeight)
        }
    }
}

/** What the system covers at the edges of the window. */
@Suppress("DEPRECATION")
class Edges(insets: WindowInsets) {
    /** Bars and the camera's cutout. */
    val bars: Rect
    /** How much of the bottom the keyboard covers, or 0. */
    val keyboard: Int

    init {
        if (Build.VERSION.SDK_INT >= 30) {
            val i = insets.getInsets(WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout())
            bars = Rect(i.left, i.top, i.right, i.bottom)
            keyboard = if (insets.isVisible(WindowInsets.Type.ime())) insets.getInsets(WindowInsets.Type.ime()).bottom else 0
        } else {
            val (l, t, r, b) = listOf(insets.systemWindowInsetLeft, insets.systemWindowInsetTop, insets.systemWindowInsetRight, insets.systemWindowInsetBottom)
            val stable = insets.stableInsetBottom
            // Nothing but a keyboard is this much higher than the bar at the bottom.
            keyboard = if (b > stable + 200) b else 0
            bars = Rect(l, t, r, if (keyboard > 0) stable else b)
        }
    }
}

fun FrameLayout.add(v: View, width: Int, height: Int, gravity: Int = Gravity.TOP or Gravity.START) =
    addView(v, FrameLayout.LayoutParams(width, height, gravity))
