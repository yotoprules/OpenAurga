package io.github.yotoprules.openaurga

import android.app.AlertDialog
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageInstaller
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.concurrent.thread

/**
 * Offers a new version of this app, downloads it and hands it to Android, which asks the user and installs it.
 * Android only accepts it if it has the same signature as this one.
 */
class Update(private val activity: MainActivity, private val look: () -> Look) {
    private val main = Handler(Looper.getMainLooper())
    private val app = activity.applicationContext
    private var progress: AlertDialog? = null
    private var receiver: BroadcastReceiver? = null

    /** The version to go on with once the user comes back from the settings. */
    private var waiting: String? = null
    /** Android's question, if it came while the app was in the background. */
    private var question: Intent? = null
    private var visible = false

    fun offer(version: String, skip: () -> Unit) {
        val l = look()
        val about = t("It is downloaded from GitHub, and then Android asks whether to install it. The app closes for that, so open it again afterwards. Your devices and settings stay.")
        val news = l.button(t("What's new")) { activity.browse(Home.page(version)) }
        val body = l.column(l.text(t("You have {version}.", "version" to BuildConfig.VERSION_NAME), 14f, l.p.quiet), l.gap(8), l.text(about), l.gap(12), Flow(activity, l.dp(8)).apply { addView(news) })
        body.setPadding(l.dp(24), l.dp(12), l.dp(24), l.dp(4))
        AlertDialog.Builder(activity).setTitle(t("OpenAurga {version} is available", "version" to version))
            .setView(android.widget.ScrollView(activity).apply { addView(body) })
            .setPositiveButton(t("Update")) { _, _ -> start(version) }
            .setNegativeButton(t("Later"), null)
            .setNeutralButton(t("Skip this version")) { _, _ -> skip() }
            .show()
    }

    private fun start(version: String) {
        if (progress != null) return
        if (app.packageManager.canRequestPackageInstalls()) return download(version)
        // Asked for first, because Android may close the app when the user allows it.
        AlertDialog.Builder(activity).setTitle(t("Allow OpenAurga to install updates"))
            .setMessage(t("Android only lets an app install updates if you allow it. Turn on the switch on the next page, then come back."))
            .setPositiveButton(t("Open settings")) { _, _ ->
                waiting = version
                runCatching { activity.startActivity(Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.fromParts("package", app.packageName, null))) }
                    .onFailure {
                        waiting = null
                        failed(version, t("Android's page for that couldn't be opened"))
                    }
            }
            .setNegativeButton(t("Cancel"), null).show()
    }

    fun started() {
        visible = true
        question?.let(::ask)
        waiting?.let {
            waiting = null
            if (app.packageManager.canRequestPackageInstalls()) download(it)
        }
    }

    fun stopped() {
        visible = false
    }

    fun close() {
        progress?.dismiss()
        progress = null
        receiver?.let(app::unregisterReceiver)
        receiver = null
    }

    private fun download(version: String) {
        val l = look()
        val cancelled = AtomicBoolean()
        val what = l.text(t("Downloading it from GitHub"))
        val bar = android.widget.ProgressBar(activity, null, android.R.attr.progressBarStyleHorizontal).apply { max = 100 }
        val body = l.column(what, bar)
        body.setPadding(l.dp(24), l.dp(16), l.dp(24), l.dp(8))
        val dialog = AlertDialog.Builder(activity).setTitle(t("Updating to {version}", "version" to version)).setView(body).setCancelable(false)
            .setNegativeButton(t("Cancel")) { _, _ ->
                cancelled.set(true)
                close()
            }.show()
        progress = dialog
        Log.line("updating to $version")
        thread(name = "update") {
            val r = runCatching {
                val file = activity.net.fetchUpdate(version) { n -> main.post { bar.progress = n } }
                if (!cancelled.get()) prepare(file) else null
            }
            main.post {
                val id = r.getOrNull()
                if (cancelled.get() || activity.isDestroyed) {
                    id?.let { runCatching { app.packageManager.packageInstaller.abandonSession(it) } }
                    return@post
                }
                what.text = t("Waiting for Android to install it")
                val committed = if (id != null) runCatching { commit(id, version) } else Result.failure(r.exceptionOrNull()!!)
                committed.exceptionOrNull()?.let {
                    Log.line("updating: $it")
                    failed(version, it.message ?: t("the download didn't work"))
                }
            }
        }
    }

    /** Gives the file to Android, which does nothing with it yet. */
    private fun prepare(file: ByteArray): Int {
        val installer = app.packageManager.packageInstaller
        // What an earlier try may have left behind.
        for (s in installer.mySessions) runCatching { installer.abandonSession(s.sessionId) }
        val about = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply {
            setAppPackageName(app.packageName)
            setSize(file.size.toLong())
            setInstallReason(PackageManager.INSTALL_REASON_USER)
        }
        val id = installer.createSession(about)
        try {
            installer.openSession(id).use { s ->
                s.openWrite("OpenAurga.apk", 0, file.size.toLong()).use {
                    it.write(file)
                    s.fsync(it)
                }
            }
        } catch (e: Exception) {
            runCatching { installer.abandonSession(id) }
            throw e
        }
        return id
    }

    private fun commit(id: Int, version: String) {
        receiver?.let(app::unregisterReceiver)
        val r = object : BroadcastReceiver() {
            override fun onReceive(context: Context, i: Intent) = answer(i, id, version)
        }
        if (Build.VERSION.SDK_INT >= 33) app.registerReceiver(r, IntentFilter(ANSWER), Context.RECEIVER_NOT_EXPORTED)
        else @Suppress("UnspecifiedRegisterReceiverFlag") app.registerReceiver(r, IntentFilter(ANSWER))
        receiver = r
        // Android adds its answer to the intent, so it has to be one that can change.
        val flags = PendingIntent.FLAG_UPDATE_CURRENT or if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0
        val to = PendingIntent.getBroadcast(app, id, Intent(ANSWER).setPackage(app.packageName), flags)
        app.packageManager.packageInstaller.openSession(id).use { it.commit(to.intentSender) }
    }

    private fun answer(i: Intent, id: Int, version: String) {
        // Before Android 13 other apps can send this too. They can't know a session, and only Android's own page may open.
        if (i.getIntExtra(PackageInstaller.EXTRA_SESSION_ID, -1) != id) return
        val status = i.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)
        val text = i.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE)
        Log.line("Android about the update: $status, $text")
        when (status) {
            PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                @Suppress("DEPRECATION")
                val asks = i.getParcelableExtra<Intent>(Intent.EXTRA_INTENT) ?: return failed(version, t("Android didn't ask"))
                if (visible) ask(asks) else question = asks
            }
            PackageInstaller.STATUS_SUCCESS -> close()
            // The user said no.
            PackageInstaller.STATUS_FAILURE_ABORTED -> close()
            else -> failed(version, when (status) {
                PackageInstaller.STATUS_FAILURE_STORAGE -> t("there isn't enough free space")
                PackageInstaller.STATUS_FAILURE_CONFLICT, PackageInstaller.STATUS_FAILURE_INCOMPATIBLE -> t("Android says that it doesn't fit the installed app")
                PackageInstaller.STATUS_FAILURE_BLOCKED -> t("this device doesn't allow it")
                else -> text ?: t("Android couldn't install it")
            })
        }
    }

    private fun ask(asks: Intent) {
        question = null
        val action = asks.action.orEmpty()
        if (!action.startsWith("android.content.pm.action.")) return
        runCatching { activity.startActivity(asks) }.onFailure {
            Log.line("could not show Android's question: $it")
            close()
        }
    }

    private fun failed(version: String, why: String) {
        close()
        if (activity.isDestroyed) return
        AlertDialog.Builder(activity).setTitle(t("The update wasn't installed"))
            .setMessage(t("It stopped: {reason}", "reason" to why.trimEnd('.', '。', '।')) + "\n\n" + t("You still have version {version}. You can also download the new one yourself.", "version" to BuildConfig.VERSION_NAME))
            .setPositiveButton(t("Try again")) { _, _ -> start(version) }
            .setNeutralButton(t("Open the download page")) { _, _ -> activity.browse(Home.page(version)) }
            .setNegativeButton(t("Close"), null).show()
    }

    private companion object {
        const val ANSWER = "io.github.yotoprules.openaurga.UPDATE"
    }
}
