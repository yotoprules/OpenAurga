package io.github.yotoprules.openaurga

import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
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
        val network = local().firstOrNull()
        // A VPN that is active knows best where things go.
        val vpn = manager.activeNetwork?.let(manager::getNetworkCapabilities)?.hasTransport(NetworkCapabilities.TRANSPORT_VPN) == true
        manager.bindProcessToNetwork(if (vpn) null else network)
        return network != null
    }

    /** The networks this device is on, in the form that [Native.discover] takes. */
    fun places(): List<String> = local().flatMap { n ->
        manager.getLinkProperties(n)?.linkAddresses.orEmpty().mapNotNull { it.address as? Inet4Address }
            .filter { !it.isLoopbackAddress && !it.isLinkLocalAddress }
            .map { it.hostAddress!!.substringBeforeLast('.') + ".*" }
    }.distinct()

    private fun fetch(address: String): Pair<Int, String> {
        val network = manager.activeNetwork ?: throw java.io.IOException("no internet connection")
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

    /** The build number of the newest firmware. */
    fun newestFirmware(): Long = fetch("https://www.aurga.com/fw/latest.txt").second.substringBefore('|').trim().toLong()

    /** The number of a version newer than this one, or null. */
    fun newerVersion(running: String): String? {
        val (status, text) = fetch("https://api.github.com/repos/yotoprules/OpenAurga/releases?per_page=10")
        if (status != 200) throw java.io.IOException("GitHub refused the request (error $status)")
        return newest(text, running)
    }

    companion object {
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
