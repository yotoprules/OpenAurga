package io.github.yotoprules.openaurga

import android.bluetooth.BluetoothDevice
import android.content.Context
import android.os.Handler
import android.os.Looper
import java.util.concurrent.Executors

/** What the user can change on one page. The AURGA takes all of it at once. The order is that of manage.rs. */
data class Config(
    val name: String, val passcode: String, val hotspotPassword: String, val country: String, val channel: String,
    val autoOff: Boolean, val wakeMac: String, val wakePort: String,
) {
    fun list() = listOf(name, passcode, hotspotPassword, country, channel, if (autoOff) "1" else "0", wakeMac, wakePort)

    companion object {
        fun of(t: List<String>) = Config(t[0], t[1], t[2], t[3], t[4], t[5] == "1", t[6], t[7])

        /** Whether the AURGA restarts to use the new settings. */
        fun restarts(a: Config, b: Config) = a.name != b.name || a.hotspotPassword != b.hotspotPassword || a.country != b.country

        /** What saving does that the user may not expect. */
        fun risks(a: Config, b: Config): List<String> = buildList {
            if (a.passcode != b.passcode) {
                add(
                    if (b.passcode.isEmpty()) t("The passcode is removed. Everyone on the same network can then see and control the connected computer.")
                    else t("The new passcode counts from now on, for every app and device that connects. Make a note of it, because this app can't recover a forgotten one."),
                )
            }
            if (a.hotspotPassword != b.hotspotPassword) {
                add(if (b.hotspotPassword.isEmpty()) t("The hotspot is open, so anyone nearby can join it.") else t("Everything that uses the AURGA's hotspot needs its new password."))
            }
            if (a.name != b.name) add(t("The AURGA's hotspot is then called \"{name}\".", "name" to b.name))
            if (!a.autoOff && b.autoOff) add(t("The hotspot turns off while the AURGA is on your Wi-Fi, so only Wi-Fi and Bluetooth are left to reach it."))
            if (restarts(a, b)) add(t("The AURGA restarts, which takes about a minute."))
        }
    }
}

/** What the AURGA says about itself. */
class Info(t: List<String>) {
    val config = Config.of(t)
    val id = t[8]
    val build = t[9]
    val network = t[10]
    val station = t[11]
    val ip = t[12]
    val onNetwork = t[13] == "1"
    val usb = t[14]
    val wireguard = t[15] == "1"
    val hasWake = t[16][0] == '1'
    val hasFixedAddress = t[16][1] == '1'
    val hasAutoOff = t[16][2] == '1'
    val hasUsb = t[16][3] == '1'
    val hasMaintenance = t[16][4] == '1'
}

class WifiNetwork(val name: String, val station: String, val secured: Boolean, val signal: Int, val channel: Int)

/** The connection to an AURGA whose settings are open. It stays while the pages are drawn anew. */
class Management(private val context: Context, val title: String, var id: String, val ip: String, private val device: BluetoothDevice?, var passcode: String) {
    val overBluetooth = device != null

    var info: Info? = null
        private set
    /** The settings as the user has changed them. */
    var edit: Config? = null
    var networks: List<WifiNetwork>? = null
        private set
    /** What is going on, in words for the user. */
    var busy: String? = null
        private set
    var problem: String? = null
    var needsPasscode = false
        private set

    private val main = Handler(Looper.getMainLooper())
    private val worker = Executors.newSingleThreadExecutor()
    private var link: BluetoothLink? = null

    @Volatile private var closed = false

    /** `then` gets what happened, "info", "networks", "joined", "away", "passcode" or "problem", and what came with it. */
    fun order(what: List<String>, busy: String, then: (String, List<String>) -> Unit) {
        this.busy = busy
        problem = null
        needsPasscode = false
        val code = passcode
        worker.execute {
            val r = try {
                if (device != null && link == null) link = BluetoothLink.open(context, device)
                Native.manage(ip, link, code, what.toTypedArray()).toList()
            } catch (e: Exception) {
                listOf("problem", code, t("the Bluetooth connection failed: {reason}", "reason" to e.message))
            }
            // A new attempt makes a new connection.
            if (r[0] == "problem") {
                link?.close()
                link = null
            }
            Log.line("device settings: ${what[0]} over ${if (overBluetooth) "Bluetooth" else "the network"}: ${r[0]}${if (r[0] == "problem") ", ${r[2]}" else ""}")
            main.post { if (!closed) done(r[0], r[1], r.drop(2), then) }
        }
    }

    private fun done(word: String, code: String, data: List<String>, then: (String, List<String>) -> Unit) {
        busy = null
        when (word) {
            "info" -> {
                val i = Info(data)
                info = i
                edit = i.config
                if (id.isEmpty()) id = i.id
            }
            "networks" -> networks = data.chunked(5).map { WifiNetwork(it[0], it[1], it[2] == "1", it[3].toInt(), it[4].toInt()) }
            "passcode" -> needsPasscode = true
            "problem" -> problem = data.firstOrNull()?.trimEnd('.', '。', '।')
        }
        if (word != "passcode") passcode = code
        then(word, data)
    }

    fun close() {
        closed = true
        worker.execute { link?.close() }
        worker.shutdown()
    }
}
