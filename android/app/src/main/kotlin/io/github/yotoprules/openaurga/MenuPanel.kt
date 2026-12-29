package io.github.yotoprules.openaurga

import android.annotation.SuppressLint
import android.graphics.drawable.GradientDrawable
import android.view.Gravity
import android.view.View
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.SeekBar

/** The menu over the picture: a sheet at the bottom of tall screens and at the side of wide ones. */
@SuppressLint("ViewConstructor")
class MenuPanel(private val look: Look, private val to: Choices, now: Now) : FrameLayout(look.context) {
    class Now(val title: String, val about: String, val full: Boolean, val wide: Boolean, val canWake: Boolean, val store: Store, val sound: Boolean, val input: Boolean, val quality: Int, val zoomed: Boolean)

    interface Choices {
        fun close()
        fun keyboard()
        fun full()
        fun sound(on: Boolean)
        fun input(on: Boolean)
        fun quality(q: Int)
        fun changed()
        fun stroke(modifiers: Int, key: Int)
        fun press(name: String, modifiers: Int, key: Int)
        fun paste()
        fun resetZoom()
        fun wake()
        fun restart()
        fun disconnect()
    }

    private val sheet: LinearLayout

    init {
        layoutDirection = look.context.resources.configuration.layoutDirection
        setBackgroundColor(0x66000000)
        contentDescription = t("Close the menu")
        setOnClickListener { to.close() }
        val s = now.store
        val list = look.column()
        val pad = look.dp(16)
        list.setPadding(pad, 0, pad, pad)

        val top = look.row()
        val words = look.column(look.text(now.title, 18f, bold = true), look.text(now.about, 13f, look.p.quiet))
        top.addView(words, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f))
        top.addView(look.icon(R.drawable.ic_close, t("Close")) { to.close() })
        top.setPaddingRelative(pad, look.dp(8), look.dp(4), look.dp(4))

        val tiles = LinearLayout(context)
        fun tile(image: Int, name: String, on: Boolean, tap: () -> Unit) {
            val v = look.column().apply {
                gravity = Gravity.CENTER_HORIZONTAL
                val back = if (on) look.shape(look.p.tint, 12) else look.shape(look.p.card, 12, look.p.edge)
                background = look.press(back, 12)
                val i = look.icon(image, "", if (on) look.p.accentText else look.p.text) {}
                i.isClickable = false
                i.background = null
                i.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
                addView(i, LinearLayout.LayoutParams(look.dp(44), look.dp(40)))
                addView(look.text(name, 12.5f).apply {
                    gravity = Gravity.CENTER
                    setPadding(look.dp(2), 0, look.dp(2), look.dp(8))
                })
                contentDescription = name
                setOnClickListener { tap() }
            }
            tiles.addView(v, LinearLayout.LayoutParams(0, MATCH_PARENT, 1f).apply { setMargins(look.dp(3), 0, look.dp(3), 0) })
        }
        if (now.input) tile(R.drawable.ic_keyboard, t("Keyboard"), false) { to.close(); to.keyboard() }
        tile(if (now.full) R.drawable.ic_full_exit else R.drawable.ic_full, if (now.full) t("Leave full screen") else t("Full screen"), false) { to.close(); to.full() }
        tile(if (now.sound) R.drawable.ic_sound else R.drawable.ic_sound_off, if (now.sound) t("Sound on") else t("Sound off"), now.sound) { to.sound(!now.sound) }
        tile(R.drawable.ic_disconnect, t("Disconnect"), false) { to.disconnect() }
        list.addView(tiles)

        val ways = TOUCH_NAMES + (t("Only watch") to t("Sends no input. One finger moves the zoomed picture."))
        list.addView(look.section(t("Touch"), look.choice(ways, if (now.input) s.touch.ordinal else ways.size - 1) { i ->
            if (i < Touch.entries.size) s.touch = Touch.entries[i]
            to.input(i < Touch.entries.size)
            to.changed()
        }, look.switch(t("Relative mouse"), t("For games that turn the view with the mouse."), s.relative) {
            s.relative = it
            to.changed()
        }, speed(look, s) { to.changed() }))

        if (now.input) {
            val flow = Flow(context, look.dp(8))
            for ((name, m, k) in STROKES) flow.addView(look.button(name) { to.stroke(m, k) })
            list.addView(look.section(t("Send keys"), flow, look.gap(10), look.button(t("Paste text from this device")) { to.close(); to.paste() }))
            val start = Flow(context, look.dp(8))
            for ((name, m, k) in START) start.addView(look.button(name) { to.close(); to.press(name, m, k) })
            val about = t("Presses the key over and over until you touch the picture. Restart the computer first, to get into its BIOS or boot menu.")
            list.addView(look.section(t("Keep pressing"), look.text(about, 13f, look.p.quiet), look.gap(10), start))
        }

        val picture = look.card(
            look.switch(t("Cut off black bars"), t("Turn it off while watching a full-screen film."), s.cutBars) {
                s.cutBars = it
                to.changed()
            },
            look.switch(t("Floating buttons"), t("In full screen. A tap with three fingers always opens this menu."), s.floating) {
                s.floating = it
                to.changed()
            },
            look.setting(t("Shape"), ""),
        )
        val shapes = Flow(context, look.dp(8))
        Store.SHAPES.forEachIndexed { i, (name, _) ->
            shapes.addView(look.button(t(name), main = i == s.shape) {
                s.shape = i
                to.changed()
                shapes.children().forEachIndexed { n, v -> v.background = look.press(if (n == i) look.shape(look.p.accent, 10) else look.shape(look.p.card, 10, look.p.edge), 10).also { (v as android.widget.TextView).setTextColor(if (n == i) android.graphics.Color.WHITE else look.p.text) } }
            })
        }
        picture.addView(shapes)
        if (now.zoomed) picture.addView(look.button(t("Back to normal size")) { to.close(); to.resetZoom() }.also { (it.layoutParams as? LinearLayout.LayoutParams)?.topMargin = look.dp(12) })
        list.addView(look.column(look.text(t("Picture"), 14f, look.p.accentText, bold = true).apply { setPaddingRelative(look.dp(4), look.dp(18), 0, look.dp(8)) }, picture))

        val qualities = listOf(Store.AUTOMATIC) + Store.QUALITIES.indices
        val names = qualities.map { q -> Store.QUALITIES.getOrNull(q)?.let { t(it) to "" } ?: (t("Automatic") to t("HD, and Streaming while HD drops frames.")) }
        list.addView(look.section(t("Network bandwidth"), look.choice(names, qualities.indexOf(now.quality)) { to.quality(qualities[it]) }))

        val device = look.card()
        if (now.canWake) device.addView(look.button(t("Wake its computer")) { to.close(); to.wake() }.apply { margin() })
        device.addView(look.button(t("Restart AURGA")) { to.close(); to.restart() })
        list.addView(look.column(look.text("AURGA", 14f, look.p.accentText, bold = true).apply { setPaddingRelative(look.dp(4), look.dp(18), 0, look.dp(8)) }, device))

        val scroll = ScrollView(context).apply { addView(list) }
        sheet = look.column(top)
        sheet.isClickable = true
        sheet.addView(scroll, LinearLayout.LayoutParams(MATCH_PARENT, 0, 1f))
        val r = look.dp(18).toFloat()
        sheet.background = GradientDrawable().apply {
            setColor(look.p.page)
            cornerRadii = if (now.wide && look.mirrored) floatArrayOf(0f, 0f, r, r, r, r, 0f, 0f) else if (now.wide) floatArrayOf(r, r, 0f, 0f, 0f, 0f, r, r) else floatArrayOf(r, r, r, r, 0f, 0f, 0f, 0f)
        }
        val screen = resources.displayMetrics
        if (now.wide) {
            add(sheet, minOf(look.dp(400), (screen.widthPixels * 0.7f).toInt()), MATCH_PARENT, Gravity.END)
            sheet.translationX = look.dp(if (look.mirrored) -80 else 80).toFloat()
        } else {
            val width = if (screen.widthPixels > look.dp(640)) look.dp(560) else MATCH_PARENT
            add(sheet, width, (screen.heightPixels * 0.66f).toInt(), Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL)
            sheet.translationY = look.dp(80).toFloat()
        }
        alpha = 0f
        animate().alpha(1f).setDuration(140).start()
        sheet.animate().translationX(0f).translationY(0f).setDuration(180).start()
    }

    private fun View.margin() {
        layoutParams = LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { bottomMargin = look.dp(8) }
    }

    fun edges(e: Edges, wide: Boolean) = sheet.setPaddingRelative(0, if (wide) e.bars.top else 0, if (!wide) 0 else if (look.mirrored) e.bars.left else e.bars.right, e.bars.bottom)

    companion object {
        val TOUCH_NAMES get() = listOf(
            t("Trackpad") to t("Move the pointer from anywhere. Tap to click."),
            t("Direct") to t("The pointer goes where you touch."),
            t("Touchscreen for Windows") to t("For touch gestures. The AURGA may need to be set to USB 2.0."),
            t("Touchscreen for Linux and Android") to t("One finger at a time."),
        )

        private val CTRL_ALT = Hid.CTRL or Hid.ALT
        private val STROKES get() = listOf(
            Triple(t("Ctrl+Alt+Del"), CTRL_ALT, Hid.DELETE), Triple(t("Windows key"), Hid.WIN, 0), Triple("Alt+Tab", Hid.ALT, Hid.TAB),
            Triple("Alt+F4", Hid.ALT, Hid.F1 + 3), Triple(t("Ctrl+Shift+Esc"), Hid.CTRL or Hid.SHIFT, Hid.ESC), Triple("Win+D", Hid.WIN, 7),
            Triple("Win+L", Hid.WIN, 15),
        ) + (1..6).map { Triple("Ctrl+Alt+F$it", CTRL_ALT, Hid.F1 + it - 1) }

        /** The keys that computers use to open their BIOS, boot menu or recovery. */
        private val START get() = listOf(Triple(t("Del"), 0, Hid.DELETE), Triple(t("Esc"), 0, Hid.ESC), Triple(t("Enter"), 0, 0x28)) +
            listOf(1, 2, 8, 9, 10, 11, 12).map { Triple("F$it", 0, Hid.F1 + it - 1) } +
            listOf(Triple(t("Ctrl+Alt+Esc"), CTRL_ALT, Hid.ESC), Triple(t("Option (Mac)"), Hid.ALT, 0), Triple(t("Cmd+R (Mac)"), Hid.WIN, 0x15))

        /** The slider for how far the pointer moves. */
        fun speed(look: Look, s: Store, changed: () -> Unit): View {
            val value = look.text("${s.speed}%", 14f, look.p.quiet)
            val bar = SeekBar(look.context).apply {
                max = 25
                progress = (s.speed - 50) / 10
                contentDescription = t("Pointer speed")
                setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
                    override fun onProgressChanged(b: SeekBar, n: Int, byUser: Boolean) {
                        s.speed = 50 + n * 10
                        value.text = "${s.speed}%"
                    }

                    override fun onStartTrackingTouch(b: SeekBar) {}
                    override fun onStopTrackingTouch(b: SeekBar) = changed()
                })
            }
            bar.minimumHeight = look.dp(40)
            return look.column(look.setting(t("Pointer speed"), "", value), bar)
        }
    }
}

fun android.view.ViewGroup.children() = (0 until childCount).map(::getChildAt)
