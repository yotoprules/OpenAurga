package io.github.yotoprules.openaurga

import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.net.wifi.WifiNetworkSpecifier
import android.os.Build
import android.os.Handler
import android.os.Looper
import java.net.HttpURLConnection
import java.net.Inet4Address
import java.net.URL
import org.json.JSONArray

/** Finds the local network, and asks websites for version numbers. */
class Net(context: Context) {
    private val manager = context.getSystemService(ConnectivityManager::class.java)

    /** Wi-Fi and cable, but never the mobile network. */
    @Suppress("DEPRECATION")
    private fun local(): List<Network> = manager.allNetworks.filter {
        val c = manager.getNetworkCapabilities(it) ?: return@filter false
        !c.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR) &&
            (c.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) || c.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET))
    }

    /**
     * Keeps the connection to the AURGA on Wi-Fi or cable. Android otherwise prefers the mobile network
     * while the Wi-Fi has no internet, as on the AURGA's own hotspot.
     */
    fun useLocal(): Boolean {
        val network = hotspot ?: local().firstOrNull()
        // A VPN that is active knows best where things go.
        val vpn = manager.activeNetwork?.let(manager::getNetworkCapabilities)?.hasTransport(NetworkCapabilities.TRANSPORT_VPN) == true
        manager.bindProcessToNetwork(if (vpn) null else network)
        return network != null
    }

    /** The networks this device is on, in the form that [Native.discover] takes. */
    fun places(): List<String> = (listOfNotNull(hotspot) + local()).distinct().flatMap { n ->
        manager.getLinkProperties(n)?.linkAddresses.orEmpty().mapNotNull { it.address as? Inet4Address }
            .filter { !it.isLoopbackAddress && !it.isLinkLocalAddress }
            .map { it.hostAddress!!.substringBeforeLast('.') + ".*" }
    }.distinct()

    val onHotspot get() = hotspot != null

    /**
     * Joins a hotspot for this app alone. Android asks the user first. `done` may come again with false
     * when the hotspot goes away.
     */
    fun joinHotspot(activity: MainActivity, name: String, password: String, done: (Boolean) -> Unit) {
        if (Build.VERSION.SDK_INT < 29) return activity.systemSettings(android.provider.Settings.ACTION_WIFI_SETTINGS)
        leaveHotspot()
        val which = WifiNetworkSpecifier.Builder().setSsid(name)
        if (password.isNotEmpty()) which.setWpa2Passphrase(password)
        val request = NetworkRequest.Builder().addTransportType(NetworkCapabilities.TRANSPORT_WIFI)
            .removeCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET).setNetworkSpecifier(which.build()).build()
        val main = Handler(Looper.getMainLooper())
        val c = object : ConnectivityManager.NetworkCallback() {
            override fun onAvailable(n: Network) {
                main.post { if (waiting === this) { hotspot = n; useLocal(); done(true) } }
            }

            override fun onUnavailable() {
                main.post { if (waiting === this) { leaveHotspot(); done(false) } }
            }

            override fun onLost(n: Network) {
                main.post { if (waiting === this) leaveHotspot() }
            }
        }
        waiting = c
        Log.line("joining the hotspot")
        runCatching { manager.requestNetwork(request, c, 60_000) }.onFailure {
            waiting = null
            Log.line("could not ask for the hotspot: $it")
            done(false)
        }
    }

    fun leaveHotspot() {
        waiting?.let { runCatching { manager.unregisterNetworkCallback(it) } }
        waiting = null
        hotspot = null
        useLocal()
    }

    /** Gets a large file. `progress` gets percent. */
    fun fetchLarge(address: String, progress: (Int) -> Unit): ByteArray {
        val network = manager.activeNetwork ?: throw java.io.IOException(t("no internet connection"))
        val c = network.openConnection(URL(address)) as HttpURLConnection
        c.connectTimeout = 15000
        c.readTimeout = 30000
        c.setRequestProperty("User-Agent", "OpenAurga")
        try {
            if (c.responseCode != 200) throw java.io.IOException(t("{who} refused the request (error {status})", "who" to c.url.host, "status" to c.responseCode))
            val size = c.contentLengthLong
            val all = java.io.ByteArrayOutputStream()
            val part = ByteArray(1 shl 16)
            c.inputStream.use { from ->
                while (true) {
                    val n = from.read(part)
                    if (n < 0) break
                    all.write(part, 0, n)
                    if (all.size() > MAX_FILE) throw java.io.IOException(t("the file is too large"))
                    if (size > 0) progress((all.size() * 100L / size).toInt().coerceAtMost(100))
                }
            }
            return all.toByteArray()
        } finally {
            c.disconnect()
        }
    }

    private fun fetch(address: String): Pair<Int, String> {
        val network = manager.activeNetwork ?: throw java.io.IOException(t("no internet connection"))
        val c = network.openConnection(URL(address)) as HttpURLConnection
        c.connectTimeout = 15000
        c.readTimeout = 15000
        c.setRequestProperty("User-Agent", "OpenAurga")
        try {
            val status = c.responseCode
            val text = (if (status < 400) c.inputStream else c.errorStream)?.use { it.readBytes().decodeToString() }.orEmpty()
            return status to text
        } finally {
            c.disconnect()
        }
    }

    /** Downloads a version of this app and compares it with the checksum that was published next to it. */
    fun fetchUpdate(version: String, progress: (Int) -> Unit): ByteArray {
        val folder = "https://github.com/yotoprules/OpenAurga/releases/download/v$version"
        val (status, sums) = fetch("$folder/SHA256SUMS.txt")
        if (status != 200) throw java.io.IOException(t("{who} refused the request (error {status})", "who" to "GitHub", "status" to status))
        val sum = sumOf(sums, APP) ?: throw java.io.IOException(t("version {version} has no checksum for {file}.", "version" to version, "file" to APP))
        val file = fetchLarge("$folder/$APP", progress)
        val got = java.security.MessageDigest.getInstance("SHA-256").digest(file).joinToString("") { "%02x".format(it) }
        if (got != sum) throw java.io.IOException(t("the download was damaged. Try again."))
        return file
    }

    /** The build number of the newest firmware. */
    fun newestFirmware(): Long = fetch("https://www.aurga.com/fw/latest.txt").second.substringBefore('|').trim().toLong()

    /** The number of a version newer than this one, or null. */
    fun newerVersion(running: String): String? {
        val (status, text) = fetch("https://api.github.com/repos/yotoprules/OpenAurga/releases?per_page=10")
        if (status != 200) throw java.io.IOException(t("{who} refused the request (error {status})", "who" to "GitHub", "status" to status))
        return newest(text, running)
    }

    companion object {
        /** Enough for any firmware of the device, and little enough for the memory of older phones. */
        private const val MAX_FILE = 128 shl 20

        private const val APP = "OpenAurga.apk"

        /** Finds a file in the output of sha256sum. */
        fun sumOf(sums: String, file: String): String? = sums.lines().map { it.trim().split(Regex("\\s+\\*?"), 2) }
            .firstOrNull { it.size == 2 && it[1] == file && it[0].length == 64 }?.get(0)?.lowercase()

        /** The AURGA's hotspot, joined for this app alone. Outlives the window. */
        private var hotspot: Network? = null
        private var waiting: ConnectivityManager.NetworkCallback? = null

        /** Compares GitHub's list of releases with the running version. Only releases with an APK count. */
        fun newest(list: String, running: String): String? {
            val releases = JSONArray(list)
            val mine = numbers(running) ?: return null
            return (0 until releases.length()).map(releases::getJSONObject)
                .filter { r ->
                    val files = r.optJSONArray("assets") ?: JSONArray()
                    (0 until files.length()).any { files.getJSONObject(it).optString("name").endsWith(".apk") }
                }
                .mapNotNull { numbers(it.optString("tag_name").removePrefix("v")) }
                .filter { compare(it, mine) > 0 }
                .maxWithOrNull(::compare)?.joinToString(".")
        }

        private fun numbers(version: String): List<Int>? =
            version.split('.').map { it.toIntOrNull() ?: return null }.takeIf { it.size == 3 }

        private fun compare(a: List<Int>, b: List<Int>) = a.zip(b).map { (x, y) -> x.compareTo(y) }.firstOrNull { it != 0 } ?: 0
    }
}
