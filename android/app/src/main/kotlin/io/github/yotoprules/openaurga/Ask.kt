package io.github.yotoprules.openaurga

import android.app.AlertDialog
import android.text.Editable
import android.text.InputFilter
import android.text.InputType
import android.text.TextWatcher
import android.view.View
import android.view.WindowManager
import android.view.inputmethod.EditorInfo
import android.widget.CheckBox
import android.widget.EditText
import android.widget.RadioButton
import android.widget.RadioGroup
import android.widget.TextView

/** The dialogs that ask for something. */
class Ask(private val activity: MainActivity, private val look: Look) {
    fun message(title: String, text: String): AlertDialog =
        AlertDialog.Builder(activity).setTitle(title).setMessage(text).setPositiveButton(t("Close"), null).show()

    fun sure(title: String, text: String, yes: String, then: () -> Unit): AlertDialog =
        AlertDialog.Builder(activity).setTitle(title).setMessage(text).setPositiveButton(yes) { _, _ -> then() }.setNegativeButton(t("Cancel"), null).show()

    private fun field(text: String, hint: String, type: Int, most: Int = 100) = EditText(activity).apply {
        inputType = type
        imeOptions = EditorInfo.IME_ACTION_DONE or EditorInfo.IME_FLAG_NO_EXTRACT_UI
        this.hint = hint
        filters = arrayOf(InputFilter.LengthFilter(most))
        setText(text)
        setSelection(this.text.length)
        minimumHeight = look.dp(48)
    }

    /** `done` returns what is wrong with the answer, or null if it is fine and the dialog can close. */
    private fun form(title: String, yes: String, views: List<View>, fields: List<EditText>, focus: Boolean = true, ready: () -> Boolean, done: () -> String?): AlertDialog {
        val problem = look.text("", 14f, look.p.bad).apply {
            visibility = View.GONE
            accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
        }
        val body = look.column(*views.toTypedArray(), problem)
        body.setPadding(look.dp(24), look.dp(12), look.dp(24), look.dp(4))
        val d = AlertDialog.Builder(activity).setTitle(title)
            .setView(android.widget.ScrollView(activity).apply { addView(body) })
            .setPositiveButton(yes, null).setNegativeButton(t("Cancel"), null).create()
        if (focus) d.window?.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_STATE_VISIBLE)
        d.show()
        val button = d.getButton(AlertDialog.BUTTON_POSITIVE)
        fun check() {
            button.isEnabled = ready()
        }
        fun finish() {
            if (!ready()) return
            val wrong = done()
            if (wrong == null) return d.dismiss()
            problem.text = wrong
            problem.visibility = View.VISIBLE
        }
        button.setOnClickListener { finish() }
        for (f in fields) {
            f.addTextChangedListener(object : TextWatcher {
                override fun beforeTextChanged(s: CharSequence?, a: Int, b: Int, c: Int) {}
                override fun onTextChanged(s: CharSequence?, a: Int, b: Int, c: Int) {}
                override fun afterTextChanged(s: Editable?) = check()
            })
            f.setOnEditorActionListener { _, _, _ ->
                finish()
                true
            }
        }
        if (focus) fields.firstOrNull()?.requestFocus()
        check()
        return d
    }

    /** A field for something secret, and the box that shows it. */
    private fun secret(text: String, hint: String, most: Int, show: String): Pair<EditText, CheckBox> {
        val hidden = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
        val shown = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD
        val f = field(text, hint, hidden, most)
        return f to CheckBox(activity).apply {
            this.text = show
            minimumHeight = look.dp(48)
            setOnCheckedChangeListener { _, on ->
                f.inputType = if (on) shown else hidden
                f.setSelection(f.text.length)
            }
        }
    }

    /** Asks for one value. */
    fun value(title: String, about: String, text: String, most: Int, secret: Boolean = false, lines: Boolean = false, then: (String) -> Unit) {
        val plain = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS or if (lines) InputType.TYPE_TEXT_FLAG_MULTI_LINE else 0
        val (f, show) = if (secret) secret(text, "", most, if (most == MAX_PASSCODE) t("Show the passcode") else t("Show the password")) else field(text, "", plain, most) to null
        if (lines) {
            f.minLines = 4
            f.imeOptions = EditorInfo.IME_FLAG_NO_EXTRACT_UI or EditorInfo.IME_FLAG_NO_ENTER_ACTION
        }
        form(title, t("OK"), listOfNotNull(look.text(about, 14f, look.p.quiet), f, show), listOf(f), ready = { true }) {
            then(f.text.toString())
            null
        }
    }

    fun pick(title: String, names: List<String>, chosen: Int, then: (Int) -> Unit) {
        AlertDialog.Builder(activity).setTitle(title).setNegativeButton(t("Cancel"), null)
            .setSingleChoiceItems(names.toTypedArray(), chosen) { d, i ->
                d.dismiss()
                then(i)
            }.show()
    }

    /** Asks for what is needed to have the AURGA join a network. `then` gets it in the form that [Native.manage] takes. */
    fun join(n: WifiNetwork?, canFix: Boolean, overBluetooth: Boolean, then: (List<String>) -> Unit) {
        val text = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
        val name = field(n?.name.orEmpty(), t("Name of the network"), text, 32)
        val (password, show) = secret("", if (n == null) t("Password, empty if it has none") else t("Password"), 64, t("Show the password"))
        val address = listOf(t("Address, such as 192.168.1.20"), t("Mask, usually 255.255.255.0"), t("Gateway, such as 192.168.1.1"), t("DNS server, may be empty"))
            .map { field("", it, InputType.TYPE_CLASS_PHONE, 15) }
        val numbers = look.column(look.text(t("Only for networks that need it. With wrong numbers, the AURGA can't be reached over this network."), 14f, look.p.quiet), *address.toTypedArray())
        numbers.visibility = View.GONE
        val fix = CheckBox(activity).apply {
            this.text = t("Give it a fixed address")
            minimumHeight = look.dp(48)
            setOnCheckedChangeListener { _, on -> numbers.visibility = if (on) View.VISIBLE else View.GONE }
        }
        val about = if (overBluetooth) t("This can take half a minute.")
        else t("The AURGA leaves the network it is on now, and gets a new address. If the password is wrong, you can only reach it by Bluetooth or through its own hotspot.")
        val secured = n?.secured != false
        val views = listOfNotNull(name.takeIf { n == null }, password.takeIf { secured }, show.takeIf { secured }, fix.takeIf { canFix }, numbers, look.text(about, 14f, look.p.quiet))
        val fields = listOfNotNull(name.takeIf { n == null }, password.takeIf { secured })
        val ready = { name.text.isNotEmpty() && (n == null || !secured || password.text.isNotEmpty()) }
        form(if (n == null) t("Join a hidden network") else t("Join {name}", "name" to n.name), t("Join"), views, fields, focus = fields.isNotEmpty(), ready = ready) {
            val what = listOf("join", n?.name ?: name.text.toString(), n?.station.orEmpty(), password.text.toString()) + if (fix.isChecked) address.map { it.text.toString().trim() } else emptyList()
            val wrong = Native.joinProblem(what.toTypedArray())
            if (wrong == null) then(what)
            wrong
        }
    }

    fun hotspot(then: (String, String) -> Unit) {
        val name = field("", t("Name, such as AURGA-1A2B3C"), InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS, 32)
        val (password, show) = secret("", t("Password, empty if it has none"), 32, t("Show the password"))
        val about = look.text(t("The hotspot has the same name as the AURGA. Android then asks whether this app may join it."), 14f, look.p.quiet)
        form(t("Join the AURGA's hotspot"), t("Join"), listOf(about, name, password, show), listOf(name, password), ready = { name.text.isNotBlank() }) {
            if (password.text.length in 1..7) return@form t("Wi-Fi passwords have at least 8 characters.")
            then(name.text.toString().trim(), password.text.toString())
            null
        }
    }

    fun passcode(title: String, wrong: Boolean, yes: String, then: (String, Boolean) -> Unit) {
        val (f, show) = secret("", t("Passcode"), MAX_PASSCODE, t("Show the passcode"))
        val remember = CheckBox(activity).apply {
            text = t("Remember it on this device")
            minimumHeight = look.dp(48)
            isChecked = true
        }
        val views = mutableListOf<View>()
        if (wrong) views += look.text(t("That passcode wasn't accepted."), 14f, look.p.bad)
        views += listOf(f, show, remember)
        form(t("Passcode for {name}", "name" to title), yes, views, listOf(f), ready = { f.text.isNotEmpty() }) {
            then(f.text.toString(), remember.isChecked)
            null
        }
    }

    fun address(store: Store, then: () -> Unit) {
        val f = field("", "192.168.1.20", InputType.TYPE_CLASS_PHONE, 15)
        val about = look.text(t("Your router's list of devices shows the AURGA's address."), 14f, look.p.quiet)
        form(t("Add by address"), t("Add"), listOf(about, f), listOf(f), ready = { f.text.isNotBlank() }) {
            val ip = f.text.toString().trim()
            when {
                '*' in ip || !Native.isPlace(ip) -> t("Type the address as four numbers, such as 192.168.1.20.")
                store.devices.any { it.ip == ip } -> t("That address is already in the list.")
                else -> {
                    store.devices.add(Device(ip = ip))
                    store.save()
                    then()
                    null
                }
            }
        }
    }

    fun place(store: Store, then: () -> Unit) {
        val f = field("", "192.168.2.*", InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS, 15)
        form(t("Search another network"), t("Add"), listOf(f), listOf(f), ready = { f.text.isNotBlank() }) {
            val place = f.text.toString().trim()
            if (!Native.isPlace(place)) return@form t("Type four numbers, or three and a star.")
            if (place !in store.places) store.places.add(place)
            store.save()
            then()
            null
        }
    }

    fun rename(device: Device, then: () -> Unit) {
        val f = field(device.title, "", InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_CAP_SENTENCES, 40)
        val about = look.text(t("The name is only used in this app."), 14f, look.p.quiet)
        form(t("Rename"), t("Rename"), listOf(about, f), listOf(f), ready = { true }) {
            val typed = f.text.toString().trim()
            device.nickname = if (typed == device.name) "" else typed
            then()
            null
        }
    }

    /** `then` gets the MAC address, or an empty text for the computer that the AURGA itself knows. */
    fun wake(device: Device, then: (String) -> Unit) {
        val f = field(device.mac, "00:11:22:33:44:55", InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS or InputType.TYPE_TEXT_FLAG_CAP_CHARACTERS, 17)
        val about = look.text(t("The AURGA sends a Wake on LAN signal to a computer on its network. That computer must have Wake on LAN turned on."), 14f, look.p.quiet)
        val group = RadioGroup(activity)
        fun option(name: String) = RadioButton(activity).apply {
            id = View.generateViewId()
            text = name
            minimumHeight = look.dp(48)
            group.addView(this)
        }
        val own = option(t("The computer set up in the AURGA's settings"))
        val other = option(t("Another computer, by its MAC address"))
        group.check(if (device.mac.isEmpty()) own.id else other.id)
        fun mac() = f.text.toString().trim()
        val d = form(t("Wake a computer"), t("Wake"), listOf(about, group, f), listOf(f), focus = false, ready = { own.isChecked || Native.isMac(mac()) }) {
            if (other.isChecked) device.mac = mac()
            then(if (own.isChecked) "" else mac())
            null
        }
        f.visibility = if (other.isChecked) View.VISIBLE else View.GONE
        group.setOnCheckedChangeListener { _, _ ->
            f.visibility = if (other.isChecked) View.VISIBLE else View.GONE
            d.getButton(AlertDialog.BUTTON_POSITIVE).isEnabled = own.isChecked || Native.isMac(mac())
        }
    }

    /**
     * Shows the firmware of a device, and offers a newer one. `passcode` is null if it isn't known.
     * The returned function fills in what the website answered.
     */
    fun firmware(device: Device, passcode: String?, install: (String) -> Unit): (Result<Long>) -> Unit {
        val build = device.answer["build"]?.toLongOrNull() ?: 0
        val installed = if (build > 0) t("Installed: build {build}", "build" to build) else t("The installed build isn't known.")
        val d = message(t("Firmware"), installed + "\n\n" + t("Asking aurga.com for the newest version"))
        return { result ->
            val n = result.getOrNull()
            val answer = when {
                n == null -> t("Couldn't check: {reason}", "reason" to result.exceptionOrNull()?.message)
                build == 0L -> t("The newest is build {n}.", "n" to n)
                n > build -> null
                else -> t("Your AURGA is up to date.")
            }
            if (d.isShowing) {
                if (answer != null) {
                    d.findViewById<TextView>(android.R.id.message)?.text = installed + "\n\n" + answer
                } else {
                    d.dismiss()
                    newFirmware(device, passcode, installed + "\n" + t("Newer: build {n}", "n" to n), install)
                }
            }
        }
    }

    private fun newFirmware(device: Device, passcode: String?, builds: String, install: (String) -> Unit) {
        val needsPasscode = passcode == null && device.answer["secured"] == "1"
        val (code, show) = secret("", t("Passcode, if it has one"), MAX_PASSCODE, t("Show the passcode"))
        val sure = CheckBox(activity).apply {
            text = t("I understand that my AURGA could stop working for good")
            minimumHeight = look.dp(48)
        }
        val views = listOfNotNull(
            look.text(builds, 14f),
            look.text(t("This can break your AURGA"), 16f, look.p.bad, bold = true).apply { setPadding(0, look.dp(12), 0, look.dp(4)) },
            look.text(RISK, 14f),
            look.text(ADVICE, 14f, look.p.quiet).apply { setPadding(0, look.dp(8), 0, look.dp(8)) },
            code.takeIf { needsPasscode }, show.takeIf { needsPasscode }, sure,
        )
        val ready = { sure.isChecked }
        val d = form(t("New firmware"), t("Install"), views, listOf(code), focus = false, ready = ready) {
            install(passcode ?: code.text.toString())
            null
        }
        sure.setOnCheckedChangeListener { _, _ -> d.getButton(AlertDialog.BUTTON_POSITIVE).isEnabled = ready() }
    }

    /** Shows how far an update has come. The user can't close it. */
    fun progress(): Pair<AlertDialog, (Int, Int) -> Unit> {
        val what = look.text(t("Downloading it from aurga.com"))
        val bar = android.widget.ProgressBar(activity, null, android.R.attr.progressBarStyleHorizontal).apply { max = 100 }
        val body = look.column(what, bar, look.text(t("Keep the AURGA plugged in, and keep this app open."), 14f, look.p.bad))
        body.setPadding(look.dp(24), look.dp(16), look.dp(24), look.dp(20))
        val d = AlertDialog.Builder(activity).setTitle(t("Installing firmware")).setView(body).setCancelable(false).show()
        return d to { kind, percent ->
            what.text = when {
                kind == 0 -> t("Downloading it from aurga.com")
                kind == 1 -> t("Sending it to your AURGA")
                percent < 100 -> t("Your AURGA is installing it")
                else -> t("Waiting for your AURGA to come back")
            }
            bar.progress = percent
        }
    }

    private companion object {
        const val MAX_PASSCODE = 16
        val RISK get() = t("If the power, the network or this app fails while it installs, the AURGA may never start again, and this app can't repair it. Installing firmware is experimental here: it copies what the official app does, and AURGA doesn't support it.")
        val ADVICE get() = t("The official app is the safer way. If you go on, plug the AURGA into a steady power supply, not into a computer that may turn off or sleep.") + " " + t("Stay close to the router, and don't leave this app until it is done.")
    }
}
