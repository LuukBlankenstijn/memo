package nl.luukblankenstijn.memo

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.os.Build
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.edit
import androidx.core.content.FileProvider
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import org.json.JSONObject

data class Release(val version: String, val apk: String, val apkName: String, val sums: String)

object Updater {
    private const val LATEST = "https://api.github.com/repos/LuukBlankenstijn/memo/releases/latest"
    private const val DAY = 24 * 60 * 60 * 1000L
    private val busy = Mutex()

    var status by mutableStateOf<String?>(null)
        private set

    val current: String get() = BuildConfig.VERSION_NAME

    suspend fun daily(context: Context) {
        val preferences = context.getSharedPreferences("updates", Context.MODE_PRIVATE)
        val last = preferences.getLong("checked", 0)
        if (System.currentTimeMillis() - last < DAY) return
        preferences.edit { putLong("checked", System.currentTimeMillis()) }
        update(context)
    }

    suspend fun update(context: Context) = busy.withLock {
        withContext(Dispatchers.IO) {
            runCatching {
                status = "Checking for updates…"
                val release = latest()
                if (release == null || !newer(release.version, current)) {
                    status = "Up to date"
                    return@runCatching
                }
                status = "Downloading ${release.version}…"
                val apk = download(release)
                status = "Installing ${release.version}…"
                install(context, apk)
            }.onFailure { status = "Update failed: ${it.message}" }
        }
    }

    private fun latest(): Release? {
        val json = JSONObject(get(LATEST).decodeToString())
        val version = json.getString("tag_name").removePrefix("v")
        val assets = json.getJSONArray("assets").let { array -> (0 until array.length()).map { array.getJSONObject(it) } }
        val abi = Build.SUPPORTED_ABIS.firstOrNull { abi -> assets.any { it.getString("name") == "memo-$version-$abi.apk" } }
            ?: return null
        val url = { name: String -> assets.first { it.getString("name") == name }.getString("browser_download_url") }
        return Release(version, url("memo-$version-$abi.apk"), "memo-$version-$abi.apk", url("SHA256SUMS"))
    }

    private fun download(release: Release): ByteArray {
        val expected = get(release.sums).decodeToString().lines()
            .map { it.trim().split(Regex("\\s+")) }
            .firstOrNull { it.size == 2 && it[1].trimStart('*') == release.apkName }
            ?.first() ?: error("${release.apkName} is missing from SHA256SUMS")
        val apk = get(release.apk)
        val actual = MessageDigest.getInstance("SHA-256").digest(apk).joinToString("") { "%02x".format(it) }
        check(actual == expected) { "checksum mismatch" }
        return apk
    }

    private fun install(context: Context, apk: ByteArray) {
        apkFile(context).writeBytes(apk)
        val installer = context.packageManager.packageInstaller
        val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply {
            setAppPackageName(context.packageName)
            setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED)
        }
        val id = installer.createSession(params)
        installer.openSession(id).use { session ->
            session.openWrite("memo.apk", 0, apk.size.toLong()).use { it.write(apk) }
            val done = PendingIntent.getBroadcast(
                context,
                id,
                Intent(context, UpdateReceiver::class.java),
                PendingIntent.FLAG_MUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
            )
            session.commit(done.intentSender)
        }
    }

    private fun get(url: String): ByteArray {
        val connection = URL(url).openConnection() as HttpURLConnection
        connection.connectTimeout = 15000
        connection.readTimeout = 60000
        connection.setRequestProperty("Accept", "application/vnd.github+json")
        try {
            check(connection.responseCode == 200) { "HTTP ${connection.responseCode} for $url" }
            return connection.inputStream.use { it.readBytes() }
        } finally {
            connection.disconnect()
        }
    }

    fun newer(candidate: String, installed: String): Boolean {
        val parse = { version: String -> version.split(".").map { it.toIntOrNull() ?: 0 } }
        return parse(candidate).zip(parse(installed)).firstOrNull { (a, b) -> a != b }?.let { (a, b) -> a > b } ?: false
    }

    fun report(message: String) {
        status = message
    }

    private fun apkFile(context: Context) = File(context.cacheDir, "updates/memo.apk").also { it.parentFile?.mkdirs() }

    fun offerManualInstall(context: Context) {
        val uri = FileProvider.getUriForFile(context, "${context.packageName}.updates", apkFile(context))
        val open = Intent(Intent.ACTION_VIEW)
            .setDataAndType(uri, "application/vnd.android.package-archive")
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
        val manager = context.getSystemService(NotificationManager::class.java)
        manager.createNotificationChannel(NotificationChannel(CHANNEL, "Updates", NotificationManager.IMPORTANCE_DEFAULT))
        manager.notify(
            CHANNEL,
            0,
            Notification.Builder(context, CHANNEL)
                .setSmallIcon(R.drawable.ic_launcher_monochrome)
                .setContentTitle("memo update ready")
                .setContentText("Tap to install")
                .setAutoCancel(true)
                .setContentIntent(PendingIntent.getActivity(context, 0, open, PendingIntent.FLAG_IMMUTABLE))
                .build(),
        )
        status = "Update downloaded: tap the notification to install"
    }

    private const val CHANNEL = "updates"
}

class UpdateReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        when (intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)) {
            PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                @Suppress("DEPRECATION")
                val confirm = intent.getParcelableExtra<Intent>(Intent.EXTRA_INTENT) ?: return
                context.startActivity(confirm.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            }
            PackageInstaller.STATUS_SUCCESS -> Updater.report("Updated")
            PackageInstaller.STATUS_FAILURE_ABORTED -> Updater.offerManualInstall(context)
            else -> Updater.report("Update failed: ${intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE)}")
        }
    }
}
