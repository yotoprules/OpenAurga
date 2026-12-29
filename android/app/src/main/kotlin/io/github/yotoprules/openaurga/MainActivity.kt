package io.github.yotoprules.openaurga

import android.app.Activity
import android.app.AlertDialog
import android.content.Context
import android.content.Intent
import android.content.pm.ActivityInfo
import android.content.res.Configuration
import android.graphics.drawable.ColorDrawable
import android.net.Uri
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.view.KeyEvent
import android.view.OrientationEventListener
import android.view.View
import android.view.WindowInsets
import android.view.WindowInsetsController
import kotlin.concurrent.thread

/** The only window: the device list and its other pages, or the picture of a connected computer. */
class MainActivity : Activity() {
    private val main = Handler(Looper.getMainLooper())
    lateinit var store: Store
        private set
    lateinit var net: Net
        private set
    lateinit var update: Update
        private set
    private lateinit var look: Look
    private var home: Home? = null
    private var screen: SessionScreen? = null

    /** The connection, from the first attempt until it ends. */
    private class Attempt(val device: Device, val passcode: String, val remember: Boolean, val session: Long, val sound: SoundPlayer)

    private var attempt: Attempt? = null
    /** Connects again once the app comes back to the front. */
    private var interrupted: Attempt? = null
    /** Whether a connection is starting or going on. */
    val busy get() = attempt != null || interrupted != null
    private var waiting: AlertDialog? = null
    private var wifi: WifiManager.WifiLock? = null

    /** Follows how the device is held after the full screen button has turned the picture. */
    private lateinit var tilt: OrientationEventListener

    override fun attachBaseContext(base: Context) {
        super.attachBaseContext(base)
        Words.use(Store.language(base), locales(base))
        // The direction of the pages and the shapes of Chinese characters depend on it.
        applyOverrideConfiguration(Configuration().apply { setLocale(java.util.Locale.forLanguageTag(Words.code)) })
    }

    /** The user's languages, as the system has them. */
    private fun locales(c: Context) = c.resources.configuration.locales.let { l -> List(l.size()) { l[it].toLanguageTag() } }

    /** Changes to the language that fits the settings, which takes a new window. */
    fun useLanguage() {
        val before = Words.code
        Words.use(store.language, locales(applicationContext))
        if (Words.code == before) return redraw()
        first = home?.page ?: Home.Page.DEVICES
        recreate()
    }

    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        Log.open(this)
        store = Store(this)
        Log.on = store.log
        Log.line("OpenAurga ${BuildConfig.VERSION_NAME}, Android ${Build.VERSION.RELEASE}, ${Build.MANUFACTURER} ${Build.MODEL}")
        net = Net(this)
        update = Update(this) { look }
        tilt = object : OrientationEventListener(this) {
            override fun onOrientationChanged(degrees: Int) = held(degrees)
        }
        if (Build.VERSION.SDK_INT >= 30) window.setDecorFitsSystemWindows(false)
        useLook()
        showHome(first)
        first = Home.Page.DEVICES
    }

    /** Takes the colours that fit the settings. Views made before keep theirs. */
    private fun useLook() {
        val dark = Look.isDark(store.theme, resources.configuration)
        val style = if (dark) R.style.Dark else R.style.Light
        setTheme(style)
        // Android only adds a theme to the ones before it. Going back to the first then gives controls the colours of the other.
        theme.setTo(resources.newTheme().apply { applyStyle(style, true) })
        look = Look(this, dark)
        window.setBackgroundDrawable(ColorDrawable(look.p.page))
    }

    private fun showHome(page: Home.Page, scroll: Int = 0, setup: Setup? = null) {
        home?.stop()
        val h = Home(this, look, page, scroll, setup)
        home = h
        setContentView(h)
        showBars(true)
        if (started) h.start()
    }

    /** Draws the pages anew, after a change that shows everywhere. */
    fun redraw() {
        val h = home ?: return
        useLook()
        showHome(h.page, h.scrolled, h.setup)
    }

    private var started = false

    override fun onStart() {
        super.onStart()
        started = true
        update.started()
        home?.start()
        interrupted?.let {
            interrupted = null
            connect(it.device, it.passcode, it.remember)
        }
    }

    override fun onStop() {
        super.onStop()
        started = false
        update.stopped()
        home?.stop()
        // Android gives no picture or steady network to apps in the background.
        attempt?.let {
            interrupted = it
            end()
        }
    }

    override fun onDestroy() {
        end()
        home?.setup?.close()
        update.close()
        super.onDestroy()
    }

    // Connecting

    /** Asks for the passcode if it isn't known, then connects. */
    fun connect(device: Device) = connect(device, device.passcode.orEmpty(), device.passcode != null)

    fun connect(device: Device, passcode: String, remember: Boolean) {
        end()
        val local = net.useLocal()
        Log.line("connecting, Wi-Fi or cable: $local")
        val session = Native.start(device.ip, device.id, passcode, store.sound, store.input, device.quality)
        val a = Attempt(device, passcode, remember, session, SoundPlayer(session))
        attempt = a
        waiting = AlertDialog.Builder(this)
            .setTitle(t("Connecting to {name}", "name" to device.title))
            .setMessage(if (local) t("This usually takes a second.") else t("This device isn't on Wi-Fi. The AURGA has to be on the same network."))
            .setNegativeButton(t("Cancel")) { _, _ -> giveUp(a) }
            .setOnCancelListener { giveUp(a) }
            .create().apply {
                // A touch beside it must not throw away a login that is under way.
                setCanceledOnTouchOutside(false)
                show()
            }
        thread(name = "news") {
            while (true) {
                val line = Native.nextNews(session, 500) ?: continue
                if (line.isEmpty()) break
                main.post { if (attempt === a) news(a, line.split('\t')) }
            }
        }
    }

    private fun giveUp(a: Attempt) {
        if (attempt !== a) return
        Log.line("connecting was cancelled")
        end()
    }

    private fun news(a: Attempt, line: List<String>) {
        if (line[0] != "stats") Log.line("session: ${line.joinToString(" ")}")
        when (line[0]) {
            "connected" -> connected(a)
            "reconnecting" -> screen?.connected(false)
            "signal" -> screen?.signal(line[1] == "1")
            "stats" -> screen?.stats(line.drop(1).map { it.toLongOrNull() ?: 0 })
            "passcode" -> {
                val wrong = line[1] == "1"
                end()
                if (wrong && a.device.passcode != null) {
                    a.device.passcode = null
                    store.save()
                }
                Ask(this, look).passcode(a.device.title, wrong, t("Connect")) { text, remember -> connect(a.device, text, remember) }
            }
            "failed" -> {
                end()
                Ask(this, look).message(t("Couldn't connect to {name}", "name" to a.device.title), line.getOrElse(1) { t("The connection ended.") })
            }
        }
    }

    private fun connected(a: Attempt) {
        screen?.let { return it.connected(true) }
        waiting?.dismiss()
        waiting = null
        if (a.remember && a.device.passcode != a.passcode && a.passcode.isNotEmpty()) {
            a.device.passcode = a.passcode
            store.save()
        }
        home?.stop()
        home = null
        @Suppress("DEPRECATION")
        val how = if (Build.VERSION.SDK_INT >= 29) WifiManager.WIFI_MODE_FULL_LOW_LATENCY else WifiManager.WIFI_MODE_FULL_HIGH_PERF
        wifi = (applicationContext.getSystemService(Context.WIFI_SERVICE) as WifiManager).createWifiLock(how, "OpenAurga").apply {
            setReferenceCounted(false)
            runCatching { acquire() }
        }
        val s = SessionScreen(this, look, store, a.device, a.session, a.sound)
        screen = s
        setContentView(s)
        s.requestApplyInsets()
    }

    /** Ends the connection, if there is one, and goes back to the device list. */
    private fun end() {
        val a = attempt ?: return
        attempt = null
        waiting?.dismiss()
        waiting = null
        val s = screen
        screen = null
        s?.end()
        wifi?.let { if (it.isHeld) it.release() }
        wifi = null
        // Saying goodbye to the AURGA can take a moment.
        thread(name = "goodbye") {
            Native.stop(a.session)
            a.sound.stop()
        }
        tilt.disable()
        requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
        if (s != null && !isDestroyed) {
            useLook()
            showHome(Home.Page.DEVICES)
        }
    }

    fun disconnect() {
        Log.line("disconnected by the user")
        end()
    }

    // Firmware

    fun installFirmware(d: Device, passcode: String) {
        net.useLocal()
        val (dialog, show) = Ask(this, look).progress()
        window.addFlags(android.view.WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        // Also goes on if the user turns the screen off.
        val awake = (getSystemService(Context.POWER_SERVICE) as android.os.PowerManager).newWakeLock(android.os.PowerManager.PARTIAL_WAKE_LOCK, "OpenAurga:firmware")
        awake.acquire(30 * 60_000L)
        Log.line("installing firmware")
        val source = object : Native.Firmware {
            override fun fetch(host: String, path: String): ByteArray? =
                runCatching { net.fetchLarge("https://$host$path") { step(0, it) } }.onFailure { Log.line("firmware download: $it") }.getOrNull()

            override fun step(kind: Int, percent: Int) {
                main.post { show(kind, percent) }
            }
        }
        thread(name = "firmware") {
            val (word, text) = Native.updateFirmware(d.ip, passcode, source)
            Log.line("installing firmware: $word, $text")
            main.post {
                if (awake.isHeld) awake.release()
                window.clearFlags(android.view.WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
                if (isDestroyed) return@post
                dialog.dismiss()
                when (word) {
                    "done" -> Ask(this, look).message(t("Firmware installed"), t("Your AURGA is back and runs build {n}.", "n" to text))
                    "before" -> Ask(this, look).message(t("The firmware wasn't installed"), t("It stopped before anything was sent: {reason}. Nothing was changed on your AURGA.", "reason" to text))
                    else -> Ask(this, look).message(t("It isn't certain what happened"), text)
                }
            }
        }
    }

    // Permissions

    private var permitted: (() -> Unit)? = null

    /** Asks for permissions. `then` comes whatever the user answers. */
    fun permit(which: Array<String>, then: () -> Unit) {
        permitted = then
        requestPermissions(which, PERMISSIONS)
    }

    override fun onRequestPermissionsResult(request: Int, which: Array<String>, results: IntArray) {
        if (request == PERMISSIONS) permitted?.invoke()
        permitted = null
    }

    // Turning the device

    /** Turns the picture whichever way the device is held, until it is held that way too. */
    fun turnTo(orientation: Int) {
        requestedOrientation = orientation
        if (tilt.canDetectOrientation()) tilt.enable()
    }

    private fun held(degrees: Int) {
        if (degrees == OrientationEventListener.ORIENTATION_UNKNOWN) return
        val wanted = requestedOrientation
        val sideways = degrees in 60..120 || degrees in 240..300
        val upright = degrees <= 30 || degrees >= 330
        val there = if (wanted == ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE) sideways else upright
        // With automatic turning off, Android would at once turn the picture back.
        val automatic = Settings.System.getInt(contentResolver, Settings.System.ACCELEROMETER_ROTATION, 0) == 1
        if (!there || !automatic) return
        tilt.disable()
        requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
    }

    override fun onConfigurationChanged(c: Configuration) {
        super.onConfigurationChanged(c)
        val s = screen
        // While connected, the words stay as they are until the next start.
        if (s != null) s.turned(c) else useLanguage()
    }

    /** Shows or hides the bars of the system. */
    fun showBars(on: Boolean) {
        if (Build.VERSION.SDK_INT >= 30) {
            val c = window.insetsController ?: return
            c.systemBarsBehavior = WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            if (on) c.show(WindowInsets.Type.systemBars()) else c.hide(WindowInsets.Type.systemBars())
            val light = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS or WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS
            c.setSystemBarsAppearance(if (look.dark) 0 else light, light)
        } else {
            var flags = View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION or View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
            if (!on) flags = flags or View.SYSTEM_UI_FLAG_HIDE_NAVIGATION or View.SYSTEM_UI_FLAG_FULLSCREEN or View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
            if (!look.dark) flags = flags or View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR or View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR
            window.decorView.systemUiVisibility = flags
        }
    }

    // Keys

    override fun dispatchKeyEvent(e: KeyEvent): Boolean {
        val s = screen
        // The keys of a connected keyboard go to the computer. Back and volume have no USB code and stay here.
        if (s != null && !s.menuOpen && s.key(e)) return true
        return super.dispatchKeyEvent(e)
    }

    @Deprecated("Newer ways need a library or Android 13")
    override fun onBackPressed() {
        val s = screen
        if (s != null) return s.back()
        val h = home
        @Suppress("DEPRECATION")
        if (h == null || !h.back()) super.onBackPressed()
    }

    // Other apps

    fun browse(address: String) {
        runCatching { startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(address))) }
            .onFailure { Ask(this, look).message(t("No browser found"), address) }
    }

    fun systemSettings(page: String) {
        runCatching { startActivity(Intent(page)) }.onFailure { Ask(this, look).message(t("Couldn't open the settings"), t("Open them from Android's own settings.")) }
    }

    fun appSettings() {
        runCatching { startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", packageName, null))) }
    }

    fun saveLog() {
        val i = Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("text/plain")
            .putExtra(Intent.EXTRA_TITLE, "openaurga-log.txt")
        runCatching { startActivityForResult(i, SAVE_LOG) }
            .onFailure { Ask(this, look).message(t("Couldn't save the log"), t("This device has no app that saves files.")) }
    }

    @Deprecated("Newer ways need a library")
    override fun onActivityResult(request: Int, result: Int, data: Intent?) {
        val to = data?.data
        if (request != SAVE_LOG || result != RESULT_OK || to == null) return
        val saved = runCatching { contentResolver.openOutputStream(to)!!.use { it.write(Log.read()) } }
        Ask(this, look).message(if (saved.isSuccess) t("Log saved") else t("Couldn't save the log"), saved.exceptionOrNull()?.message ?: t("It holds no passcodes, typed text or pictures."))
    }

    private companion object {
        /** The page to begin with. */
        var first = Home.Page.DEVICES
        const val SAVE_LOG = 1
        const val PERMISSIONS = 2
    }
}
