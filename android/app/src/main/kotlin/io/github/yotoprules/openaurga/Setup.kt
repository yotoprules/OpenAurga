package io.github.yotoprules.openaurga

import android.app.AlertDialog
import android.os.Build
import android.view.View
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.LinearLayout
import android.widget.ProgressBar

/** The pages that find an AURGA over Bluetooth and change its own settings. [Home] shows them in place of the device list. */
class Setup(private val activity: MainActivity) {
    /** Set by whichever [Home] shows this at the moment. */
    lateinit var home: Home
    private val store get() = activity.store
    private val look get() = home.look
    private val ask get() = Ask(activity, look)

    // Finding one over Bluetooth

    private val bluetooth = Bluetooth(activity)
    private var heard = linkedMapOf<String, Heard>()
    private var missing: String? = null
    private var searching = false

    /** The AURGA whose settings are open. */
    var open: Management? = null
        private set

    fun nearby() {
        heard.clear()
        search()
        if (bluetooth.missing() != null) activity.permit(Bluetooth.permissions) { search() }
    }

    private fun search() {
        missing = bluetooth.missing()
        searching = missing == null
        if (searching) bluetooth.search({ h ->
            val old = heard[h.id]
            // The name can come later than the rest.
            heard[h.id] = if (h.name.isEmpty() && old != null) Heard(h.id, old.name, h.device, h.signal) else h
            if (old == null || old.name != heard[h.id]?.name) home.fill()
        }, {
            Log.line("bluetooth: $it")
            missing = it
            searching = false
            home.fill()
        })
        home.fill()
    }

    fun close() {
        bluetooth.stop()
        open?.close()
        open = null
    }

    /** The app went to the back or came to the front. */
    fun seen(on: Boolean) {
        if (open != null) return
        if (on) search() else bluetooth.stop()
    }

    val title get() = open?.title ?: "Set up by Bluetooth"

    fun show(add: (View, Int) -> Unit) {
        val m = open
        if (m != null) return settings(m, add)
        add(look.text("Use this for a new AURGA, or for one that isn't on your Wi-Fi. It needs power and has to be in the same room.", 14f, look.p.quiet), 4)
        for (h in heard.values) {
            val known = store.devices.firstOrNull { it.id.equals(h.id, ignoreCase = true) }
            val strength = if (h.signal >= -60) "Strong signal" else if (h.signal >= -80) "Good signal" else "Weak signal, move closer"
            val name = h.name.ifEmpty { "AURGA" }
            add(look.card(look.setting(name, strength + if (known != null) ". In your list as ${known.title}." else "", look.button("Settings", main = true) {
                bluetooth.stop()
                open(Management(activity, name, h.id, "", h.device, known?.passcode.orEmpty()))
            })), 14)
        }
        val m2 = missing
        if (m2 != null) {
            val buttons = Flow(activity, look.dp(8)).apply {
                addView(look.button("Try again", main = true) { nearby() })
                if (m2.startsWith("Allow")) addView(look.button("App permissions") { activity.appSettings() })
                if (m2.startsWith("Bluetooth is turned off")) addView(look.button("Bluetooth settings") { activity.systemSettings(android.provider.Settings.ACTION_BLUETOOTH_SETTINGS) })
                if (m2.startsWith("Turn on the location")) addView(look.button("Location settings") { activity.systemSettings(android.provider.Settings.ACTION_LOCATION_SOURCE_SETTINGS) })
            }
            add(look.card(look.text(m2, 14f, look.p.bad), look.gap(10), buttons), 14)
        } else if (heard.isEmpty()) {
            add(look.card(
                waiting("Looking for an AURGA nearby"),
                look.text("If none appears, unplug the AURGA, plug it in again and wait a minute. Close the official app, because only one app can be connected at a time.", 14f, look.p.quiet),
            ), 14)
        }
    }

    private fun waiting(text: String) = look.row().apply {
        setPadding(0, 0, 0, look.dp(8))
        addView(ProgressBar(activity), LinearLayout.LayoutParams(look.dp(24), look.dp(24)))
        addView(look.text(text).apply { setPadding(look.dp(12), 0, 0, 0) }, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f))
    }

    // The settings of one

    fun open(d: Device) = open(Management(activity, d.title, d.id, d.ip, null, d.passcode.orEmpty()))

    private fun open(m: Management) {
        open?.close()
        open = m
        load(m, false)
    }

    /** The entry in the list for the AURGA whose settings are open. */
    private fun entry(m: Management) = store.devices.firstOrNull {
        if (m.id.isNotEmpty() && it.id.isNotEmpty()) it.id.equals(m.id, ignoreCase = true) else m.ip.isNotEmpty() && it.ip == m.ip
    }

    private fun load(m: Management, remember: Boolean) = order(m, listOf("load"), "Connecting") { word, _ ->
        if (word == "info" && remember) keep(m, always = true)
        if (word == "passcode") askPasscode(m)
    }

    private fun askPasscode(m: Management) {
        ask.passcode(m.title, m.passcode.isNotEmpty(), "Continue") { code, remember ->
            m.passcode = code
            load(m, remember)
        }
    }

    /** Remembers the passcode that counts now, but only where the user chose to have one remembered. */
    private fun keep(m: Management, always: Boolean = false) {
        val d = entry(m) ?: return
        if ((d.passcode == null && !always) || d.passcode == m.passcode) return
        d.passcode = m.passcode.ifEmpty { null }
        store.save()
    }

    private fun order(m: Management, what: List<String>, busy: String, then: (String, List<String>) -> Unit = { _, _ -> }) {
        activity.net.useLocal()
        m.order(what, busy) { word, data ->
            home.fill()
            then(word, data)
        }
        home.fill()
    }

    /** Back to the list, with a word on what happens next. */
    private fun leave(title: String, text: String) {
        home.closeSetup()
        ask.message(title, text)
    }

    /** For everything after which the AURGA goes away for a while. */
    private fun away(m: Management, what: List<String>, busy: String, title: String, text: String) = order(m, what, busy) { word, _ -> if (word == "away") leave(title, text) }

    private fun settings(m: Management, add: (View, Int) -> Unit) {
        val i = m.info
        m.problem?.let { add(look.card(look.text(if (i == null) "Couldn't open the settings: $it." else "That didn't work: $it.", 14f, look.p.bad)), 14) }
        m.busy?.let { return add(look.card(waiting(it)), 14) }
        if (i == null) {
            val again = look.button("Try again", main = true) { if (m.needsPasscode) askPasscode(m) else load(m, false) }
            return add(look.card(look.text(if (m.needsPasscode) "This AURGA asks for its passcode." else "Nothing was changed.", 14f, look.p.quiet), look.gap(10), Flow(activity, 0).apply { addView(again) }), 14)
        }
        val e = m.edit ?: i.config
        fun change(new: Config) {
            m.edit = new
            home.fill()
        }
        add(look.text("Connected ${if (m.overBluetooth) "by Bluetooth" else "over the network"}. Firmware ${i.build}", 13f, look.p.quiet), 2)

        // Wi-Fi
        val about = if (i.network.isEmpty()) "Choose yours to use the AURGA from every room." else if (i.onNetwork) "Connected, with the address ${i.ip}" else "Not connected at the moment"
        val forget = look.button("Forget") {
            ask.sure("Forget this network?", "The AURGA leaves this network. After that, you can only reach it by Bluetooth or through its own hotspot.", "Forget") {
                order(m, listOf("forget", i.network, i.station), "Forgetting the network") { word, _ ->
                    if (word != "away") return@order
                    if (m.overBluetooth) load(m, false) else leave("Network forgotten", "${m.title} leaves \"${i.network}\". You can still reach it by Bluetooth, or through its own hotspot.")
                }
            }
        }
        val wifi = look.card(look.setting(i.network.ifEmpty { "Not on a Wi-Fi network" }, about, if (i.network.isEmpty()) null else forget))
        wifi.addView(Flow(activity, look.dp(8)).apply {
            addView(look.button(if (m.networks == null) "Choose a network" else "Look again") { order(m, listOf("networks"), "Looking for Wi-Fi networks, which takes a few seconds") })
            addView(look.button("Hidden network") { join(m, i, null) })
        })
        m.networks?.let { all ->
            if (all.isEmpty()) wifi.addView(look.text("The AURGA sees no networks. Try again, or move it closer to the router.", 14f, look.p.quiet))
            for (n in all) wifi.addView(look.setting(n.name, "Signal ${n.signal}%, ${if (n.channel > 14) "5 GHz" else "2.4 GHz"}${if (n.secured) "" else ", no password"}", look.button("Join") { join(m, i, n) }))
        }
        add(look.titled("Wi-Fi network", wifi), 0)

        fun row(title: String, value: String, tap: () -> Unit) = look.setting(title, value, look.button("Change", tap = tap))
        add(look.section(
            "Name and passcode",
            row("Name", e.name) { ask.value("Name", "Also the name of its hotspot.", e.name, 32) { change(e.copy(name = it.trim())) } },
            row("Passcode", if (e.passcode.isEmpty()) "None" else "Set") {
                ask.value("Passcode", "4 to 16 characters. Leave it empty for no passcode.", e.passcode, 16, secret = true) { change(e.copy(passcode = it)) }
            },
        ), 0)

        val regions = regions
        val here = regions.firstOrNull { it[0] == e.country }
        val hotspot = look.section(
            "The AURGA's own hotspot",
            row("Password", if (e.hotspotPassword.isEmpty()) "None, so anyone can join" else "Set") {
                ask.value("Hotspot password", "8 to 32 characters. Leave it empty for an open hotspot.", e.hotspotPassword, 32, secret = true) { change(e.copy(hotspotPassword = it)) }
            },
            row("Country", here?.get(1) ?: e.country) {
                ask.pick("Country", regions.map { it[1] }, regions.indexOf(here)) {
                    val channels = regions[it][2].split(' ')
                    change(e.copy(country = regions[it][0], channel = if (e.channel in channels) e.channel else channels[0]))
                }
            },
            row("Channel", e.channel) {
                val channels = here?.get(2)?.split(' ') ?: listOf(e.channel)
                ask.pick("Channel", channels, channels.indexOf(e.channel)) { change(e.copy(channel = channels[it])) }
            },
        )
        val card = hotspot.getChildAt(1) as LinearLayout
        if (i.hasAutoOff) card.addView(look.switch("Turn off while on Wi-Fi", "Turns the hotspot off while the AURGA is on your network.", e.autoOff) { change(e.copy(autoOff = it)) })
        card.addView(look.gap(8))
        card.addView(Flow(activity, 0).apply {
            addView(look.button("Join it with this device") {
                activity.net.joinHotspot(activity, i.config.name, i.config.hotspotPassword) { ok -> joined(ok) }
            })
        })
        add(hotspot, 0)

        if (i.hasWake) add(look.section(
            "Wake on LAN",
            row("MAC address", e.wakeMac.ifEmpty { "None" }) {
                ask.value("MAC address", "Of the computer that \"Wake a computer\" starts, such as 00:11:22:33:44:55. Leave it empty for none.", e.wakeMac, 17) {
                    val typed = it.trim()
                    change(e.copy(wakeMac = Native.tidyMac(typed).ifEmpty { typed }))
                }
            },
            row("Port", if (e.wakePort == "0") "The usual one" else e.wakePort) {
                ask.value("Port", "Leave it empty for the usual one.", if (e.wakePort == "0") "" else e.wakePort, 5) { change(e.copy(wakePort = it.trim().ifEmpty { "0" })) }
            },
        ), 0)

        if (i.hasUsb) add(look.section(
            "Keyboard and mouse connection",
            look.text("USB 2.0 is smoother, and \"Touchscreen for Windows\" needs it. USB 1.1 helps if the computer or its BIOS doesn't react to the keyboard.", 13f, look.p.quiet),
            look.setting("USB mode", if (i.usb == "1") "USB 2.0" else "USB 1.1", look.button(if (i.usb == "1") "Use 1.1" else "Use 2.0") {
                ask.sure("Change the USB mode?", "The AURGA restarts, which takes about a minute.", "Change") {
                    away(m, listOf("usb", if (i.usb == "1") "0" else "1"), "Changing the USB mode", "Restarting your AURGA", "${m.title} is restarting. It appears in the list again in about a minute.")
                }
            }),
        ), 0)

        if (i.hasMaintenance) {
            val buttons = Flow(activity, look.dp(8)).apply {
                addView(look.button(if (i.wireguard) "Replace" else "Set up") {
                    ask.value("WireGuard", "Paste the configuration, which begins with [Interface].", "", 8000, lines = true) {
                        if ("[Interface]" !in it || "[Peer]" !in it) ask.message("That isn't a configuration", "It needs a part that begins with [Interface] and one that begins with [Peer].")
                        else order(m, listOf("wireguard", it.trim()), "Setting up WireGuard")
                    }
                })
                if (i.wireguard) addView(look.button("Turn off") { order(m, listOf("wireguard", ""), "Turning WireGuard off") })
            }
            add(look.section("WireGuard", look.setting(if (i.wireguard) "On" else "Off", "Has the AURGA join a WireGuard network of your own."), buttons), 0)
        }

        val care = look.card()
        entry(m)?.takeIf { !m.overBluetooth }?.let { d -> care.addView(look.setting("Firmware", "Build ${i.build}", look.button("Check") { home.firmware(d, m.passcode) })) }
        if (i.hasMaintenance) {
            care.addView(look.setting("Restart the AURGA", "Takes about a minute.", look.button("Restart") {
                ask.sure("Restart your AURGA?", "Nobody can use it for about a minute. Its settings stay.", "Restart") {
                    away(m, listOf("restart"), "Restarting", "Restarting your AURGA", "${m.title} is restarting. It appears in the list again in about a minute.")
                }
            }))
            care.addView(look.setting("Factory settings", "Erases the AURGA's name, passcode and Wi-Fi network.", look.button("Reset") {
                ask.sure("Erase all of the AURGA's settings?", "The AURGA forgets its name, its passcode, your Wi-Fi and everything else on this page. This can't be undone.\n\nYou then have to set it up again, by Bluetooth or through its hotspot.", "Erase") {
                    order(m, listOf("reset"), "Resetting") { word, _ ->
                        if (word != "away") return@order
                        entry(m)?.passcode = null
                        store.save()
                        leave("Resetting your AURGA", "${m.title} restarts with its factory settings. In about two minutes, use \"Set up by Bluetooth\" to connect it to your Wi-Fi again.")
                    }
                }
            }))
        }
        if (care.childCount > 0) add(look.titled("Maintenance", care), 0)
    }

    /** What is below the page while there is something to save, or null. */
    fun saveBar(): View? {
        val m = open ?: return null
        val i = m.info ?: return null
        val e = m.edit ?: return null
        if (e == i.config || m.busy != null) return null
        val wrong = Native.problem(e.list().toTypedArray())
        val save = look.button("Save", main = true) {
            val risks = Config.risks(i.config, e)
            val restarts = risks.any { "restarts" in it }
            fun go() = order(m, listOf("save") + i.config.list() + e.list(), "Saving") { word, _ ->
                if (word == "info" || word == "away") keep(m)
                if (word == "away") leave(if (restarts) "Restarting your AURGA" else "Saved", "${m.title} appears in the list again in about a minute.")
                if (word == "info") home.say("Saved on your AURGA.")
                if (word == "passcode") askPasscode(m)
                // What the user typed isn't lost.
                if (word == "problem") m.edit = e.also { home.fill() }
            }
            if (risks.isEmpty()) go() else ask.sure("Save these changes?", risks.joinToString("\n\n"), "Save") { go() }
        }
        save.isEnabled = wrong == null
        save.alpha = if (wrong == null) 1f else 0.5f
        val undo = look.button("Undo") {
            m.edit = i.config
            home.fill()
        }
        val words = look.column(look.text("Unsaved changes", bold = true), look.text(wrong ?: "Nothing changes until you save.", 13f, if (wrong == null) look.p.quiet else look.p.bad))
        return look.row().apply {
            setBackgroundColor(look.p.card)
            setPadding(look.dp(16), look.dp(10), look.dp(16), look.dp(10))
            addView(words, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f))
            addView(undo, LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { marginEnd = look.dp(8) })
            addView(save)
            layoutParams = LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT)
        }
    }

    private fun join(m: Management, i: Info, n: WifiNetwork?) = ask.join(n, i.hasFixedAddress, m.overBluetooth) { what ->
        val name = what[1]
        order(m, what, "Joining $name, which can take half a minute") { word, data ->
            if (word != "joined") return@order
            val ip = data[0]
            if (ip.isNotEmpty()) {
                val d = entry(m) ?: Device(id = m.id, name = i.config.name).also(store.devices::add)
                d.ip = ip
                store.save()
                leave("Connected to your Wi-Fi", "${m.title} is on \"$name\" now, with the address $ip. If this device is on the same network, you can connect.")
            } else if (m.overBluetooth) {
                m.problem = "the AURGA hasn't got onto \"$name\". The password may be wrong, or the signal too weak"
                home.fill()
            } else {
                leave("Switching networks", "${m.title} is switching to \"$name\" and gets a new address there. It appears in the list again if this device is on the same network.\n\nIf it doesn't come back in two minutes, the password may be wrong: use \"Set up by Bluetooth\" or join the AURGA's own hotspot to try again.")
            }
        }
    }

    // The hotspot

    /** Asks for the hotspot's name and password, for when they aren't known from the AURGA itself. */
    fun askHotspot() = ask.hotspot { name, password -> activity.net.joinHotspot(activity, name, password) { ok -> joined(ok) } }

    private fun joined(ok: Boolean) {
        if (ok) {
            home.closeSetup()
            home.say("Joined the AURGA's hotspot.")
        } else {
            ask.message("Couldn't join the hotspot", "Check that the AURGA has power and is near. The hotspot is off if \"Turn off while on Wi-Fi\" is on in its settings.")
        }
    }

    companion object {
        /** Code, name and channels of every country. */
        private val regions by lazy { Native.regions().toList().chunked(3) }
        val canJoinHotspot get() = Build.VERSION.SDK_INT >= 29
    }
}
