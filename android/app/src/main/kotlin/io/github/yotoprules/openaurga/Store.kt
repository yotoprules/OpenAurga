package io.github.yotoprules.openaurga

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import org.json.JSONArray
import org.json.JSONObject

/** A device in the list. */
class Device(
    /** From discovery. Empty until a device that was added by address has answered. */
    var id: String = "",
    var ip: String = "",
    /** The device's own name. */
    var name: String = "",
    /** The user's name for it, if any. */
    var nickname: String = "",
    var passcode: String? = null,
    /** 0 to 3, [Store.AUTOMATIC], or -1 to leave the device's own setting alone. */
    var quality: Int = -1,
    /** The last address typed for waking a computer. */
    var mac: String = "",
) {
    /** The fields of its latest answer. Empty while it doesn't answer. */
    var answer: Map<String, String> = emptyMap()

    val title get() = listOf(nickname, name, ip).firstOrNull { it.isNotEmpty() } ?: "AURGA"
    val online get() = answer.isNotEmpty()
    val canWake get() = (answer["flags"]?.toLongOrNull(16) ?: 0) and 4 != 0L
}

enum class Theme { SYSTEM, LIGHT, DARK }

/** What touching the picture does. */
enum class Touch { TRACKPAD, DIRECT, WINDOWS, OTHER }

/** What the app remembers. */
class Store(context: Context) {
    private val saved = context.getSharedPreferences("settings", Context.MODE_PRIVATE)

    var devices = mutableListOf<Device>()
    /** Other addresses and networks to search. */
    var places = mutableListOf<String>()
    /** The code of the chosen language, or empty to use the system's. */
    var language = ""
    var theme = Theme.SYSTEM
    var sound = true
    var input = true
    var touch = Touch.TRACKPAD
    var relative = false
    /** Percent. */
    var speed = 100
    var cutBars = true
    var shape = 0
    var floating = true
    var softwareVideo = false
    var checkUpdates = true
    /** The version that the user doesn't want to be asked about, if any. */
    var skipUpdate = ""
    var log = true

    init {
        load()
    }

    private inline fun <reified T : Enum<T>> choice(key: String, usual: T) =
        enumValues<T>().firstOrNull { it.name == saved.getString(key, null) } ?: usual

    private fun load() {
        language = saved.getString("language", null) ?: language
        theme = choice("theme", theme)
        touch = choice("touch", touch)
        sound = saved.getBoolean("sound", sound)
        input = saved.getBoolean("input", input)
        relative = saved.getBoolean("relative", relative)
        speed = saved.getInt("speed", speed)
        cutBars = saved.getBoolean("cut_bars", cutBars)
        shape = saved.getInt("shape", shape).coerceIn(SHAPES.indices)
        floating = saved.getBoolean("floating", floating)
        softwareVideo = saved.getBoolean("software_video", softwareVideo)
        checkUpdates = saved.getBoolean("check_updates", checkUpdates)
        skipUpdate = saved.getString("skip_update", null).orEmpty()
        log = saved.getBoolean("log", log)
        runCatching {
            val list = JSONArray(saved.getString("places", "[]"))
            places = MutableList(list.length()) { list.getString(it) }
        }
        runCatching {
            val list = JSONArray(saved.getString("devices", "[]"))
            devices = MutableList(list.length()) {
                val d = list.getJSONObject(it)
                Device(
                    d.optString("id"), d.optString("ip"), d.optString("name"), d.optString("nickname"),
                    d.optString("passcode").ifEmpty { null }?.let(Secrets::reveal), d.optInt("quality", -1), d.optString("mac"),
                )
            }
        }
    }

    fun save() {
        val list = devices.map { d ->
            JSONObject().put("id", d.id).put("ip", d.ip).put("name", d.name).put("nickname", d.nickname)
                .put("passcode", d.passcode?.let(Secrets::hide) ?: "").put("quality", d.quality).put("mac", d.mac)
        }
        saved.edit()
            .putString("language", language).putString("theme", theme.name).putString("touch", touch.name)
            .putBoolean("sound", sound).putBoolean("input", input).putBoolean("relative", relative).putInt("speed", speed)
            .putBoolean("cut_bars", cutBars).putInt("shape", shape).putBoolean("floating", floating)
            .putBoolean("software_video", softwareVideo).putBoolean("check_updates", checkUpdates).putString("skip_update", skipUpdate).putBoolean("log", log)
            .putString("places", JSONArray(places).toString()).putString("devices", JSONArray(list).toString())
            .apply()
    }

    /** Everything but the devices goes back to how it was at first. */
    fun reset() {
        val list = saved.getString("devices", "[]")
        saved.edit().clear().putString("devices", list).apply()
        val fresh = devices
        language = ""
        theme = Theme.SYSTEM
        touch = Touch.TRACKPAD
        sound = true
        input = true
        relative = false
        speed = 100
        cutBars = true
        shape = 0
        floating = true
        softwareVideo = false
        checkUpdates = true
        skipUpdate = ""
        log = true
        places = mutableListOf()
        devices = fresh
        save()
    }

    /** Takes in the devices that answered a search, in the form that [Native.discover] returns. */
    fun found(lines: String) {
        val answers = lines.lines().filter { it.isNotBlank() }.map { line ->
            val parts = line.split('\t')
            parts[0] to parts.drop(1).associate { it.substringBefore('=') to it.substringAfter('=', "") }
        }
        devices.forEach { it.answer = emptyMap() }
        for ((ip, fields) in answers) {
            val id = fields["id"].orEmpty()
            val d = devices.firstOrNull { id.isNotEmpty() && it.id == id }
                ?: devices.firstOrNull { (it.id.isEmpty() || id.isEmpty()) && it.ip == ip }
                ?: Device().also(devices::add)
            d.id = id
            d.ip = ip
            d.name = fields["mds"] ?: "AURGA"
            d.answer = fields
        }
        if (answers.isNotEmpty()) save()
    }

    companion object {
        /** The chosen language, for before everything else is loaded. */
        fun language(c: Context) = c.getSharedPreferences("settings", Context.MODE_PRIVATE).getString("language", null).orEmpty()

        /** Names of the picture shapes, and what they are. The first one keeps the shape as it is sent. */
        val SHAPES = listOf(mark("As sent") to 0f, "16:10" to 1.6f, "16:9" to 16 / 9f, "4:3" to 4 / 3f, "21:9" to 21 / 9f)
        val QUALITIES = listOf(mark("Internet (lowest)"), mark("Streaming"), "HD", mark("Game (highest)"))

        /** The app switches between the settings as needed. */
        const val AUTOMATIC = 4
    }
}

/** Encrypts passcodes with a key that never leaves the phone's key store. */
object Secrets {
    private const val NAME = "passcodes"
    private const val HOW = "AES/GCM/NoPadding"

    private fun key(): SecretKey {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (store.getKey(NAME, null) as? SecretKey)?.let { return it }
        val spec = KeyGenParameterSpec.Builder(NAME, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .build()
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").run {
            init(spec)
            generateKey()
        }
    }

    /** Null if it can't be encrypted. It is then not stored. */
    fun hide(text: String): String? = runCatching {
        val c = Cipher.getInstance(HOW).apply { init(Cipher.ENCRYPT_MODE, key()) }
        Base64.encodeToString(c.iv + c.doFinal(text.toByteArray()), Base64.NO_WRAP)
    }.onFailure { Log.line("could not encrypt a passcode: $it") }.getOrNull()

    fun reveal(stored: String): String? = runCatching {
        val data = Base64.decode(stored, Base64.NO_WRAP)
        val c = Cipher.getInstance(HOW).apply { init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, data, 0, 12)) }
        String(c.doFinal(data, 12, data.size - 12))
    }.onFailure { Log.line("could not decrypt a passcode: $it") }.getOrNull()
}
