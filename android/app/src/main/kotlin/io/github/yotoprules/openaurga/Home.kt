package io.github.yotoprules.openaurga

import android.annotation.SuppressLint
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.text.TextUtils
import android.view.Gravity
import android.view.View
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.PopupMenu
import android.widget.ProgressBar
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import kotlin.concurrent.thread

/** The pages outside of a connection. The bar to change between them is at the bottom, or at the side of wide screens. */
@SuppressLint("ViewConstructor")
class Home(private val activity: MainActivity, val look: Look, page: Page, scroll: Int, setup: Setup? = null) : FrameLayout(activity) {
    enum class Page(val title: String, val image: Int) {
        DEVICES("Devices", R.drawable.ic_screen), SETTINGS("Settings", R.drawable.ic_settings), HELP("Help", R.drawable.ic_help),
    }

    var page = page
        private set
    private val main = Handler(Looper.getMainLooper())
    private val store = activity.store
    private val wide = resources.configuration.screenWidthDp >= 600
    private val body = LinearLayout(activity)
    private val content = look.column()
    private val scroller = ScrollView(activity)
    private val tabs = LinearLayout(activity)

    /** Setting up an AURGA, in place of the device list. */
    var setup = setup
        private set
    /** Holds the page, and below it what stays in sight while it scrolls. */
    private val pane = look.column()
    private var saveBar: View? = null

    val scrolled get() = scroller.scrollY

    init {
        setup?.home = this
        setBackgroundColor(look.p.page)
        body.orientation = if (wide) LinearLayout.HORIZONTAL else LinearLayout.VERTICAL
        tabs.orientation = if (wide) LinearLayout.VERTICAL else LinearLayout.HORIZONTAL
        tabs.setBackgroundColor(look.p.side)
        for (p in Page.entries) tabs.addView(tab(p), if (wide) LinearLayout.LayoutParams(look.dp(96), look.dp(76)) else LinearLayout.LayoutParams(0, look.dp(62), 1f))
        val middle = Middle(activity, look.dp(680))
        middle.addView(content)
        scroller.addView(middle, MATCH_PARENT, WRAP_CONTENT)
        scroller.isFillViewport = true
        scroller.clipToPadding = false
        if (wide) body.addView(tabs, LinearLayout.LayoutParams(WRAP_CONTENT, MATCH_PARENT))
        pane.addView(scroller, LinearLayout.LayoutParams(MATCH_PARENT, 0, 1f))
        body.addView(pane, if (wide) LinearLayout.LayoutParams(0, MATCH_PARENT, 1f) else LinearLayout.LayoutParams(MATCH_PARENT, 0, 1f))
        if (!wide) body.addView(tabs, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT))
        addView(body, LayoutParams(MATCH_PARENT, MATCH_PARENT))
        setOnApplyWindowInsetsListener { _, insets ->
            val e = Edges(insets).bars
            if (wide) pane.setPadding(0, 0, e.right, e.bottom)
            if (wide) {
                tabs.setPadding(e.left, e.top + look.dp(12), 0, e.bottom)
                scroller.setPadding(0, e.top, 0, 0)
            } else {
                tabs.setPadding(e.left, 0, e.right, e.bottom)
                scroller.setPadding(e.left, e.top, e.right, 0)
            }
            insets
        }
        fill()
        if (scroll > 0) scroller.post { scroller.scrollTo(0, scroll) }
    }

    /** Keeps lines from getting too long on large screens. */
    private class Middle(context: android.content.Context, private val most: Int) : FrameLayout(context) {
        override fun onMeasure(w: Int, h: Int) {
            val side = maxOf(0, (MeasureSpec.getSize(w) - most) / 2)
            setPadding(side, 0, side, 0)
            super.onMeasure(w, h)
        }
    }

    private fun tab(p: Page) = look.column().apply {
        gravity = Gravity.CENTER
        val image = ImageView(context).apply {
            setImageResource(p.image)
            scaleType = ImageView.ScaleType.CENTER
        }
        addView(image, LinearLayout.LayoutParams(look.dp(56), look.dp(30)))
        val name = look.text(p.title, 12f, bold = true).apply {
            gravity = Gravity.CENTER
            setPadding(0, look.dp(3), 0, 0)
        }
        addView(name)
        background = look.press(null, 12)
        contentDescription = p.title
        setOnClickListener { show(p) }
        tag = p
    }

    fun show(p: Page) {
        setup?.close()
        setup = null
        page = p
        scroller.scrollTo(0, 0)
        fill()
    }

    private fun open(what: Setup.() -> Unit) {
        val s = Setup(activity)
        s.home = this
        setup = s
        scroller.scrollTo(0, 0)
        s.what()
    }

    fun closeSetup() {
        show(Page.DEVICES)
        search()
    }

    /** Goes back by one page. Returns false on the first one. */
    fun back(): Boolean {
        if (setup == null && page == Page.DEVICES) return false
        show(Page.DEVICES)
        return true
    }

    private fun setupPage(s: Setup) {
        val top = look.row()
        top.addView(look.button("Back") { back() }, LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { marginEnd = look.dp(12) })
        top.addView(look.heading(s.title), LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f))
        add(top)
        s.show(::add)
        s.saveBar()?.let {
            saveBar = it
            pane.addView(it)
        }
    }

    fun fill() {
        saveBar?.let(pane::removeView)
        saveBar = null
        for (t in tabs.children()) {
            val on = t.tag == page
            t as LinearLayout
            t.isSelected = on
            val color = if (on) look.p.accentText else look.p.quiet
            (t.getChildAt(0) as ImageView).apply {
                imageTintList = android.content.res.ColorStateList.valueOf(color)
                background = if (on) look.shape(look.p.tint, 15) else null
            }
            (t.getChildAt(1) as TextView).setTextColor(color)
        }
        content.removeAllViews()
        content.setPadding(look.dp(16), look.dp(18), look.dp(16), look.dp(24))
        when (page) {
            Page.DEVICES -> setup?.let(::setupPage) ?: devices()
            Page.SETTINGS -> settings()
            Page.HELP -> help()
        }
    }

    private fun add(v: View, gap: Int = 0) =
        content.addView(v, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = look.dp(gap) })

    fun say(text: String) = Toast.makeText(activity, text, Toast.LENGTH_SHORT).show()

    // Searching

    private var running = false
    private var searching = false
    private var again = false
    private val next = Runnable { search() }

    /** Searches for as long as the pages can be seen. */
    fun start() {
        if (running) return
        running = true
        setup?.seen(true)
        search()
        // Android may keep the app going for weeks.
        if (store.checkUpdates && (!checked || SystemClock.elapsedRealtime() - checkedAt > DAY)) checkUpdate(false)
        offerUpdate()
    }

    fun stop() {
        running = false
        setup?.seen(false)
        main.removeCallbacks(next)
    }

    private fun search() {
        main.removeCallbacks(next)
        if (!running) return
        if (searching) {
            again = true
            return
        }
        searching = true
        activity.net.useLocal()
        val places = activity.net.places()
        val all = (places + store.places + store.devices.map { it.ip }).filter { it.isNotEmpty() }.distinct()
        thread(name = "search") {
            val found = Native.discover(all.joinToString("\n"))
            main.post {
                searching = false
                if (!running) return@post
                if (!searched || found.lines().count { it.isNotBlank() } != store.devices.count { it.online }) {
                    Log.line("search: ${places.size} networks, ${found.lines().count { it.isNotBlank() }} devices answered")
                }
                onNetwork = places.isNotEmpty()
                searched = true
                val before = store.devices.map(::describe)
                store.found(found)
                // Drawing the page anew would take away a menu that is open, so only if something is different.
                if (page == Page.DEVICES && setup == null && (before != store.devices.map(::describe) || !drawn)) fill()
                if (again) {
                    again = false
                    search()
                } else {
                    main.postDelayed(next, if (store.devices.any { it.online }) 15_000 else 4_000)
                }
            }
        }
    }

    private fun describe(d: Device) = listOf(d.title, d.ip, d.online, d.answer["build"])

    /** Whether the page was drawn with the result of a search. */
    private var drawn = false

    // Devices

    private fun devices() {
        drawn = searched
        val top = look.row()
        top.addView(look.heading("Devices"), LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f))
        if (!searched) {
            top.addView(ProgressBar(activity).apply { contentDescription = "Searching" }, LinearLayout.LayoutParams(look.dp(24), look.dp(24)).apply { marginEnd = look.dp(12) })
        }
        top.addView(look.button("Add by address") {
            Ask(activity, look).address(store) {
                fill()
                search()
            }
        })
        add(top)
        if (activity.net.onHotspot) {
            add(look.card(look.setting("On the AURGA's hotspot", "This app uses it while the rest of the device stays as it was.", look.button("Leave") {
                activity.net.leaveHotspot()
                fill()
                search()
            })), 14)
        }
        if (searched && !onNetwork && store.devices.none { it.online }) {
            add(look.card(look.text("This device isn't on Wi-Fi", 16f, bold = true), look.text("OpenAurga works on your local network. Join the Wi-Fi that your AURGA is on.", 14f, look.p.quiet)), 14)
        }
        if (store.devices.isEmpty()) add(noDevices(), 14)
        store.devices.forEach { add(deviceCard(it), 14) }
        add(look.titled("New AURGA, or not on this Wi-Fi", look.card(Flow(activity, look.dp(8)).apply {
            addView(look.button("Set up by Bluetooth", main = store.devices.isEmpty()) { open { nearby() } })
            addView(look.button("Join its hotspot") {
                if (!Setup.canJoinHotspot) activity.systemSettings(android.provider.Settings.ACTION_WIFI_SETTINGS)
                else Setup(activity).apply { home = this@Home }.askHotspot()
            })
        })), 0)
    }

    private fun noDevices() = look.card().apply {
        setPadding(look.dp(20), look.dp(36), look.dp(20), look.dp(36))
        addView(ImageView(context).apply {
            setImageResource(R.drawable.ic_screen)
            imageTintList = android.content.res.ColorStateList.valueOf(look.p.quiet)
        }, LinearLayout.LayoutParams(MATCH_PARENT, look.dp(48)))
        for (t in listOf(
            look.text(if (searched) "No AURGA found" else "Looking for your AURGA", 18f, bold = true),
            look.text("Check that it has power and is on the same network as this device. If it's new, or not on your Wi-Fi yet, set it up by Bluetooth.", 14f, look.p.quiet),
        )) {
            t.gravity = Gravity.CENTER
            t.setPadding(0, look.dp(8), 0, 0)
            addView(t)
        }
    }

    private fun deviceCard(d: Device): View {
        val image = ImageView(activity).apply {
            setImageResource(R.drawable.ic_screen)
            imageTintList = android.content.res.ColorStateList.valueOf(look.p.accentText)
            background = look.shape(look.p.tint, 12)
            scaleType = ImageView.ScaleType.CENTER
        }
        val build = d.answer["build"].orEmpty()
        val (word, color) = when {
            d.online -> "Online" to look.p.good
            searched -> "Not answering" to look.p.quiet
            else -> "Looking for it" to look.p.quiet
        }
        fun line(t: TextView) = t.apply {
            maxLines = 1
            ellipsize = TextUtils.TruncateAt.END
        }
        val words = look.column(
            line(look.text(d.title, 17f, bold = true)),
            line(look.text(d.ip + if (build.isEmpty()) "" else "   Firmware $build", 13f, look.p.quiet)),
            look.text("● $word", 13f, color).apply { contentDescription = word },
        )
        val more = look.icon(R.drawable.ic_more, "More for ${d.title}") {}
        more.setOnClickListener { deviceMenu(d, it) }
        val row = look.row()
        row.addView(image, LinearLayout.LayoutParams(look.dp(48), look.dp(48)))
        row.addView(words, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f).apply { marginStart = look.dp(14) })
        row.addView(more, LinearLayout.LayoutParams(look.dp(48), look.dp(48)))
        val connect = look.button("Connect", main = true) { activity.connect(d) }
        val card = look.card(row)
        if (wide) row.addView(connect, 2) else card.addView(connect, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = look.dp(12) })
        return card
    }

    private fun deviceMenu(d: Device, at: View) {
        val ask = Ask(activity, look)
        val items = mutableListOf<Pair<String, () -> Unit>>()
        if (d.online) items += "AURGA settings" to { open { open(d) } }
        items += "Rename" to {
            ask.rename(d) {
                store.save()
                fill()
            }
        }
        if (d.online) {
            items += "Wake a computer" to { ask.wake(d) { mac -> wake(d, mac) } }
            items += "Check for new firmware" to { firmware(d, d.passcode) }
        }
        if (d.passcode != null) items += "Forget passcode" to {
            d.passcode = null
            store.save()
            say("Passcode forgotten.")
        }
        items += "Remove from the list" to {
            ask.sure("Remove ${d.title}?", "Its name and passcode are forgotten. It appears again when a search finds it.", "Remove") {
                store.devices.remove(d)
                store.save()
                fill()
            }
        }
        PopupMenu(activity, at, Gravity.END).apply {
            items.forEachIndexed { i, (name, _) -> menu.add(0, i, i, name) }
            setOnMenuItemClickListener {
                items[it.itemId].second()
                true
            }
            show()
        }
    }

    /** `passcode` is null if it isn't known. */
    fun firmware(d: Device, passcode: String?) {
        val answer = Ask(activity, look).firmware(d, passcode) { code ->
            closeSetup()
            activity.installFirmware(d, code)
        }
        thread {
            val r = runCatching { activity.net.newestFirmware() }
            main.post { answer(r) }
        }
    }

    private fun wake(d: Device, mac: String) {
        store.save()
        thread {
            val problem = Native.wake(d.ip, d.id, mac)
            main.post { say(if (problem == null) "Asked your AURGA to wake the computer." else "Couldn't send the wake request: $problem.") }
        }
    }

    // Settings

    private fun settings() {
        val s = store
        add(look.heading("Settings"))
        add(look.section("Theme", look.choice(listOf("Same as the system" to "", "Light" to "", "Dark" to ""), s.theme.ordinal) {
            s.theme = Theme.entries[it]
            s.save()
            activity.redraw()
        }))
        fun switch(title: String, about: String, on: Boolean, set: (Boolean) -> Unit) = look.switch(title, about, on) {
            set(it)
            s.save()
        }
        add(look.section(
            "When connecting",
            switch("Play sound", "Turning it off also saves bandwidth.", s.sound) { s.sound = it },
            switch("Send touch and keyboard", "Turn it off to only watch.", s.input) { s.input = it },
        ))
        add(look.section(
            "Touch",
            look.choice(MenuPanel.TOUCH_NAMES, s.touch.ordinal) {
                s.touch = Touch.entries[it]
                s.save()
            },
            switch("Relative mouse", "For games that turn the view with the mouse.", s.relative) { s.relative = it },
            MenuPanel.speed(look, s) { s.save() },
        ))
        add(look.section(
            "Picture",
            switch("Cut off black bars", "Keeps the pointer in line when the computer adds bars around its desktop. Turn it off while watching a full-screen film.", s.cutBars) { s.cutBars = it },
            switch("Floating buttons", "In full screen, for the menu and the keyboard.", s.floating) { s.floating = it },
            switch("Decode video on the processor", "Use it if the picture is broken. It is slower.", s.softwareVideo) { s.softwareVideo = it },
        ))
        val places = look.card(look.text("The networks this device is on are always searched. Add others here, such as 192.168.2.* or 10.0.0.7.", 14f, look.p.quiet))
        for (p in s.places) places.addView(look.setting(p, "", look.icon(R.drawable.ic_close, "Remove $p") {
            s.places.remove(p)
            s.save()
            fill()
        }))
        places.addView(look.gap(10))
        places.addView(Flow(activity, look.dp(8)).apply {
            addView(look.button("Add") {
                Ask(activity, look).place(s) {
                    fill()
                    search()
                }
            })
        })
        add(look.titled("Where to search", places))
        val about = when {
            checking -> "Checking"
            problem != null -> "Couldn't check: $problem"
            newer != null -> "Version $newer is available."
            checked -> "This is the newest version."
            else -> ""
        }
        val update = look.row().apply {
            val n = newer
            if (n != null) addView(look.button("Update", main = true) {
                offer = true
                offerUpdate()
            })
            else if (!checking) addView(look.button("Check now") { checkUpdate(true) })
        }
        add(look.section(
            "Updates",
            switch("Check when starting", "Asks GitHub for the newest version of OpenAurga.", s.checkUpdates) { s.checkUpdates = it },
            look.setting("OpenAurga ${BuildConfig.VERSION_NAME}", about, update),
        ))
        add(look.section(
            "Troubleshooting",
            switch("Keep a log", "Never holds passcodes, typed text or pictures.", s.log) {
                s.log = it
                Log.on = it
            },
            look.setting("Log file", "Save it to send it with a problem report.", look.button("Save") { activity.saveLog() }),
        ))
        add(look.section("Reset", look.setting("Reset all settings", "Your devices and their passcodes stay.", look.button("Reset") {
            Ask(activity, look).sure("Reset all settings?", "Everything on this page goes back to how it started, including the places to search.", "Reset") {
                s.reset()
                Log.on = s.log
                activity.redraw()
                say("Settings reset.")
            }
        })))
    }

    /** Asks about a new version, once nothing else is in the way. */
    private fun offerUpdate() {
        val version = newer ?: return
        if (!offer || !running || setup != null || activity.busy) return
        offer = false
        activity.update.offer(version) {
            store.skipUpdate = version
            store.save()
        }
    }

    /** `asked` is whether the user wants to know, also about a version they skipped. */
    private fun checkUpdate(asked: Boolean) {
        if (checking) return
        checking = true
        problem = null
        if (page == Page.SETTINGS) fill()
        thread(name = "update") {
            val r = runCatching { activity.net.newerVersion(BuildConfig.VERSION_NAME) }
            main.post {
                checking = false
                checked = r.isSuccess
                checkedAt = SystemClock.elapsedRealtime()
                newer = r.getOrNull()
                offer = newer != null && (asked || newer != store.skipUpdate)
                problem = r.exceptionOrNull()?.let { it.message ?: "no answer" }
                problem?.let { Log.line("update check: $it") }
                if (page == Page.SETTINGS) fill()
                offerUpdate()
            }
        }
    }

    // Help

    private fun help() {
        add(look.heading("Help"))
        fun pairs(title: String, list: List<Pair<String, String>>) {
            val card = look.card()
            for ((name, text) in list) {
                card.addView(look.text(name, 15f, bold = true).apply { setPadding(0, look.dp(6), 0, 0) })
                card.addView(look.text(text, 14f, look.p.quiet).apply { setPadding(0, look.dp(2), 0, look.dp(6)) })
            }
            add(look.titled(title, card))
        }
        pairs("Touch", listOf(
            "Tap" to "Click. Tap twice to double-click.",
            "Tap with two fingers" to "Right-click",
            "Move one finger" to "Move the pointer",
            "Move two fingers" to "Scroll",
            "Hold, then move" to "Drag",
            "Pinch" to "Zoom the picture",
            "Tap twice with two fingers" to "Show or hide the keyboard",
            "Tap with three fingers" to "Open the menu",
        ))
        pairs("Typing", listOf(
            "The keyboard covers something" to "In direct and touchscreen mode, one finger moves the picture while the keyboard is open, and two fingers zoom it. A tap still goes to the computer.",
            "Getting into the BIOS" to "Restart the computer, then choose its key under \"Keep pressing\" in the menu.",
        ))
        pairs("Full screen", listOf(
            "Turn the device on its side" to "The picture fills the screen. Turn it back to leave full screen.",
            "Automatic rotation is off" to "Use the full screen button above the picture, or the one in the menu.",
        ))
        pairs("Mouse, pen and keyboard", listOf(
            "Connected to this device" to "They work as on a computer. Ctrl + right-click opens the menu.",
        ))
        pairs("If something isn't right", listOf(
            "The AURGA isn't found" to "Check that it has power and that this device is on the same Wi-Fi, then add it by its address.",
            "Three fingers take a screenshot" to "Some phones use three fingers for that. Turn it off in the phone's settings, or use the menu button.",
            "The pointer stops short of the edges" to "Turn on \"Cut off black bars\". If a film is playing, turn it off instead.",
            "The picture is slow or breaks up" to "Choose Automatic or a lower network bandwidth in the menu, or move closer to the router.",
            "Touchscreen mode does nothing" to "Some computers need the AURGA set to USB 2.0, which you change in \"AURGA settings\".",
            "Typed text is missing letters" to "The AURGA types text on the connected computer and only knows plain English characters.",
        ))
        add(look.section(
            "About",
            look.text("OpenAurga ${BuildConfig.VERSION_NAME}. An independent client for AURGA Viewer, not made or supported by AURGA. It works on your local network and doesn't use an AURGA account.", 14f),
            look.gap(10),
            look.text("Copyright © 2026 the OpenAurga contributors. This is free software under the GNU General Public License version 3, and comes with no warranty. You may share and change it under that licence if you credit OpenAurga.", 14f),
            look.gap(12),
            Flow(activity, look.dp(8)).apply {
                addView(look.button("Licences") { licences() })
                addView(look.button("Source code") { activity.browse("https://github.com/yotoprules/OpenAurga") })
            },
        ))
    }

    private fun licences() {
        val files = listOf("Credit" to "NOTICE.md", "GNU General Public License" to "LICENSE", "Libraries in this app" to "THIRD-PARTY-LICENSES-android.txt")
        android.app.AlertDialog.Builder(activity).setTitle("Licences")
            .setItems(files.map { it.first }.toTypedArray()) { _, i ->
                val text = runCatching { activity.assets.open(files[i].second).use { it.readBytes().decodeToString() } }.getOrElse { "The text is missing from this app." }
                Ask(activity, look).message(files[i].first, text)
            }
            .setNegativeButton("Close", null).show()
    }

    companion object {
        // Kept while the pages are drawn anew.
        private var searched = false
        private var onNetwork = true
        private var checked = false
        private var checking = false
        private var newer: String? = null
        private var checkedAt = 0L
        private var offer = false
        private const val DAY = 24 * 60 * 60_000L
        private var problem: String? = null

        /** The page with the downloads of a version. */
        fun page(version: String) = "https://github.com/yotoprules/OpenAurga/releases/tag/v$version"
    }
}
