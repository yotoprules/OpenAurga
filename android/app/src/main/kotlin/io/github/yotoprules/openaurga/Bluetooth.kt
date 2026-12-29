package io.github.yotoprules.openaurga

import android.Manifest
import android.annotation.SuppressLint
import android.bluetooth.BluetoothDevice
import android.bluetooth.BluetoothGatt
import android.bluetooth.BluetoothGattCallback
import android.bluetooth.BluetoothGattCharacteristic
import android.bluetooth.BluetoothGattDescriptor
import android.bluetooth.BluetoothManager
import android.bluetooth.BluetoothProfile
import android.bluetooth.BluetoothStatusCodes
import android.bluetooth.le.ScanCallback
import android.bluetooth.le.ScanResult
import android.bluetooth.le.ScanSettings
import android.content.Context
import android.content.pm.PackageManager
import android.location.LocationManager
import android.os.Build
import java.io.IOException
import java.util.UUID
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit

/** An AURGA that was heard over Bluetooth. */
class Heard(val id: String, val name: String, val device: BluetoothDevice, val signal: Int)

/** Searches for AURGA devices nearby. The caller has asked for [Bluetooth.permissions] before. */
@SuppressLint("MissingPermission")
class Bluetooth(private val context: Context) {
    private val adapter = context.getSystemService(BluetoothManager::class.java)?.adapter
    private var callback: ScanCallback? = null

    enum class Lack { PERMISSION, ON, LOCATION, OTHER }

    /** What kind of thing the latest answer of [missing] or [search] is about. */
    var lacks = Lack.OTHER
        private set

    /** What the user has to change first, or null. */
    fun missing(): String? = when {
        adapter == null || !context.packageManager.hasSystemFeature(PackageManager.FEATURE_BLUETOOTH_LE) -> because(Lack.OTHER, t("This device has no Bluetooth that fits the AURGA."))
        permissions.any { context.checkSelfPermission(it) != PackageManager.PERMISSION_GRANTED } ->
            if (Build.VERSION.SDK_INT >= 31) because(Lack.PERMISSION, t("Allow OpenAurga to find nearby devices. If Android no longer asks, do it in the app's permissions."))
            else because(Lack.PERMISSION, t("Allow OpenAurga to use the location. This version of Android demands it for any Bluetooth search. OpenAurga doesn't look at where you are."))
        !adapter.isEnabled -> because(Lack.ON, t("Bluetooth is turned off."))
        Build.VERSION.SDK_INT < 31 && !locationOn() -> because(Lack.LOCATION, t("Turn on the location in Android's settings. This version of Android demands it for any Bluetooth search."))
        else -> null
    }

    private fun because(l: Lack, text: String) = text.also { lacks = l }

    private fun locationOn(): Boolean {
        val m = context.getSystemService(LocationManager::class.java) ?: return true
        if (Build.VERSION.SDK_INT >= 28) return m.isLocationEnabled
        return m.isProviderEnabled(LocationManager.GPS_PROVIDER) || m.isProviderEnabled(LocationManager.NETWORK_PROVIDER)
    }

    /** `found` can come many times for the same device. Both functions are called on the main thread. */
    fun search(found: (Heard) -> Unit, failed: (String) -> Unit) {
        stop()
        val scanner = adapter?.bluetoothLeScanner ?: return failed(because(Lack.ON, t("Bluetooth is turned off.")))
        val c = object : ScanCallback() {
            override fun onScanResult(type: Int, r: ScanResult) {
                val record = r.scanRecord ?: return
                val id = record.getManufacturerSpecificData(COMPANY)?.let(Native::advert) ?: return
                found(Heard(id, record.deviceName.orEmpty(), r.device, r.rssi))
            }

            override fun onScanFailed(code: Int) = failed(because(Lack.OTHER, t("The Bluetooth search didn't start (error {code}). Turn Bluetooth off and on again.", "code" to code)))
        }
        callback = c
        val how = ScanSettings.Builder().setScanMode(ScanSettings.SCAN_MODE_LOW_LATENCY).build()
        runCatching { scanner.startScan(null, how, c) }.onFailure { failed(because(Lack.OTHER, t("The Bluetooth search didn't start."))) }
    }

    fun stop() {
        val c = callback ?: return
        callback = null
        runCatching { adapter?.bluetoothLeScanner?.stopScan(c) }
    }

    companion object {
        /** The number that marks the AURGA's own data in what it broadcasts. */
        private const val COMPANY = 0x5351

        val permissions = if (Build.VERSION.SDK_INT >= 31) arrayOf(Manifest.permission.BLUETOOTH_SCAN, Manifest.permission.BLUETOOTH_CONNECT)
        else arrayOf(Manifest.permission.ACCESS_FINE_LOCATION)
    }
}

/** A connection to the characteristic that takes the AURGA's commands. Everything here waits, so it needs a thread of its own. */
@SuppressLint("MissingPermission")
class BluetoothLink private constructor(context: Context, device: BluetoothDevice) : BluetoothGattCallback(), Native.Link {
    private val events = LinkedBlockingQueue<String>()
    private val heard = LinkedBlockingQueue<ByteArray>()
    private var characteristic: BluetoothGattCharacteristic? = null

    @Volatile private var lost = false
    private val gatt: BluetoothGatt = device.connectGatt(context, false, this, BluetoothDevice.TRANSPORT_LE) ?: throw IOException(t("Bluetooth is turned off"))

    /** Waits for one of these steps to be done. */
    private fun await(step: String, seconds: Long) {
        val end = System.nanoTime() + TimeUnit.SECONDS.toNanos(seconds)
        while (true) {
            val e = events.poll(end - System.nanoTime(), TimeUnit.NANOSECONDS) ?: throw IOException(t("it took too long"))
            if (e == step) return
            if (e == LOST || e == "$step failed") throw IOException(if (e == LOST) t("the Bluetooth connection was lost") else t("the AURGA refused it"))
        }
    }

    private fun prepare() {
        await("connected", 12)
        if (!gatt.discoverServices()) throw IOException(t("the Bluetooth connection was lost"))
        await("services", 12)
        val c = gatt.services.flatMap { it.characteristics }.firstOrNull {
            Native.isCommandCharacteristic(it.uuid.toString()) && it.properties and BluetoothGattCharacteristic.PROPERTY_NOTIFY != 0
        } ?: throw IOException(t("the device doesn't offer its settings over Bluetooth"))
        gatt.setCharacteristicNotification(c, true)
        characteristic = c
        // The official app skips this step, so the device may send its answers even if it fails.
        c.getDescriptor(NOTIFY)?.let {
            if (writeDescriptor(it)) runCatching { await("descriptor", 5) }
        }
        if (lost) throw IOException(t("the Bluetooth connection was lost"))
    }

    @Suppress("DEPRECATION")
    private fun writeDescriptor(d: BluetoothGattDescriptor): Boolean {
        val on = BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE
        if (Build.VERSION.SDK_INT >= 33) return gatt.writeDescriptor(d, on) == BluetoothStatusCodes.SUCCESS
        d.value = on
        return gatt.writeDescriptor(d)
    }

    @Suppress("DEPRECATION")
    override fun write(piece: ByteArray): String? = try {
        val c = characteristic!!
        val how = BluetoothGattCharacteristic.WRITE_TYPE_DEFAULT
        events.removeAll { it.startsWith("written") }
        val begun = if (Build.VERSION.SDK_INT >= 33) {
            gatt.writeCharacteristic(c, piece, how) == BluetoothStatusCodes.SUCCESS
        } else {
            c.writeType = how
            c.value = piece
            gatt.writeCharacteristic(c)
        }
        if (lost || !begun) throw IOException(t("the Bluetooth connection was lost"))
        await("written", 8)
        null
    } catch (e: IOException) {
        t("the Bluetooth connection failed: {reason}", "reason" to e.message)
    }

    override fun next(wait: Int): ByteArray? = heard.poll(wait.toLong(), TimeUnit.MILLISECONDS) ?: if (lost) throw IOException(t("the Bluetooth connection was lost")) else null

    fun close() {
        lost = true
        gatt.disconnect()
        gatt.close()
    }

    override fun onConnectionStateChange(g: BluetoothGatt, status: Int, state: Int) {
        if (state == BluetoothProfile.STATE_CONNECTED && status == BluetoothGatt.GATT_SUCCESS) {
            events.add("connected")
        } else if (state != BluetoothProfile.STATE_CONNECTING) {
            lost = true
            events.add(LOST)
        }
    }

    private fun done(step: String, status: Int) {
        events.add(if (status == BluetoothGatt.GATT_SUCCESS) step else "$step failed")
    }

    override fun onServicesDiscovered(g: BluetoothGatt, status: Int) = done("services", status)
    override fun onDescriptorWrite(g: BluetoothGatt, d: BluetoothGattDescriptor, status: Int) = done("descriptor", status)
    override fun onCharacteristicWrite(g: BluetoothGatt, c: BluetoothGattCharacteristic, status: Int) = done("written", status)

    override fun onCharacteristicChanged(g: BluetoothGatt, c: BluetoothGattCharacteristic, value: ByteArray) {
        heard.add(value)
    }

    @Deprecated("For Android 12 and older")
    @Suppress("DEPRECATION")
    override fun onCharacteristicChanged(g: BluetoothGatt, c: BluetoothGattCharacteristic) {
        if (Build.VERSION.SDK_INT < 33) c.value?.let { heard.add(it.clone()) }
    }

    companion object {
        private const val LOST = "lost"
        private val NOTIFY: UUID = UUID.fromString("00002902-0000-1000-8000-00805f9b34fb")

        /** Tries up to three times, because the first connection after a search often fails. */
        fun open(context: Context, device: BluetoothDevice): BluetoothLink {
            var problem: IOException? = null
            repeat(3) {
                val l = BluetoothLink(context.applicationContext, device)
                try {
                    l.prepare()
                    return l
                } catch (e: IOException) {
                    problem = e
                    l.close()
                    Thread.sleep(600)
                }
            }
            throw problem!!
        }
    }
}
