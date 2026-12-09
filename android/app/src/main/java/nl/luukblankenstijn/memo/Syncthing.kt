package nl.luukblankenstijn.memo

import android.content.Context
import java.io.File
import java.net.HttpURLConnection
import java.net.ServerSocket
import java.net.URL
import java.util.UUID
import kotlinx.coroutines.delay
import org.json.JSONObject

class Syncthing(private val context: Context) {
    private val preferences = context.getSharedPreferences("syncthing", Context.MODE_PRIVATE)
    private var process: Process? = null
    private var port = 0

    val apiKey: String = preferences.getString("api_key", null)
        ?: UUID.randomUUID().toString().also { preferences.edit().putString("api_key", it).apply() }

    val url: String get() = "http://127.0.0.1:$port"

    val running: Boolean get() = process?.isAlive == true

    @Synchronized
    fun start() {
        if (running) return
        port = ServerSocket(0).use { it.localPort }
        val home = File(context.filesDir, "syncthing").also { it.mkdirs() }
        val binary = File(context.applicationInfo.nativeLibraryDir, "libsyncthing.so")
        process = ProcessBuilder(
            binary.path, "serve",
            "--home=${home.path}",
            "--gui-address=127.0.0.1:$port",
            "--gui-apikey=$apiKey",
            "--no-browser", "--no-restart", "--no-upgrade",
        ).apply {
            environment()["HOME"] = home.path
            environment()["STNODEFAULTFOLDER"] = "1"
            redirectErrorStream(true)
            redirectOutput(File(context.cacheDir, "syncthing.log"))
        }.start()
    }

    @Synchronized
    fun stop() {
        val running = process ?: return
        process = null
        runCatching { request("POST", "/rest/system/shutdown") }
        if (!running.waitFor(10, java.util.concurrent.TimeUnit.SECONDS)) running.destroy()
    }

    suspend fun awaitReady(): Boolean {
        repeat(60) {
            if (!running) return false
            if (runCatching { request("GET", "/rest/noauth/health") == 200 }.getOrDefault(false)) return true
            delay(500)
        }
        return false
    }

    suspend fun awaitIdle(minimum: Long, maximum: Long) {
        delay(minimum)
        val deadline = System.currentTimeMillis() + maximum - minimum
        while (System.currentTimeMillis() < deadline) {
            val status = runCatching { folderStatus() }.getOrNull()
            if (status != null && status.optString("state") == "idle" && status.optLong("needTotalItems") == 0L) return
            delay(3000)
        }
    }

    private fun folderStatus(): JSONObject {
        val connection = open("GET", "/rest/db/status?folder=memo")
        return connection.inputStream.use { JSONObject(it.reader().readText()) }
    }

    private fun request(method: String, path: String): Int = open(method, path).run {
        responseCode.also { disconnect() }
    }

    private fun open(method: String, path: String): HttpURLConnection =
        (URL(url + path).openConnection() as HttpURLConnection).apply {
            requestMethod = method
            connectTimeout = 2000
            readTimeout = 10000
            setRequestProperty("X-API-Key", apiKey)
        }
}
