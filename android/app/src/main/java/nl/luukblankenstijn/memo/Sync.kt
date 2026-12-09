package nl.luukblankenstijn.memo

import android.app.Application
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.IBinder
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.edit
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.ProcessLifecycleOwner
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.NetworkType
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import java.io.File
import java.time.LocalTime
import java.time.format.DateTimeFormatter
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import memo.ffi.SyncAgent
import memo.ffi.SyncException
import memo.ffi.SyncSettings

enum class Background(val label: String) { WHILE_OPEN("Every 15 minutes"), ALWAYS("Always") }

class MemoApplication : Application() {
    lateinit var sync: SyncController
        private set

    override fun onCreate() {
        super.onCreate()
        sync = SyncController(this)
        ProcessLifecycleOwner.get().lifecycle.addObserver(sync)
        sync.schedule()
    }
}

val Context.sync: SyncController get() = (applicationContext as MemoApplication).sync

class SyncController(private val context: Context) : DefaultLifecycleObserver {
    private val preferences = context.getSharedPreferences("sync", Context.MODE_PRIVATE)
    private val syncthing = Syncthing(context)
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val cycles = Mutex()
    private var foreground: Job? = null
    private var visible = false

    var registry by mutableStateOf(preferences.getString("registry", "").orEmpty())
        private set
    var certificate by mutableStateOf(preferences.getString("certificate", null))
        private set
    var discovery by mutableStateOf(preferences.getString("discovery", "").orEmpty())
        private set
    var relay by mutableStateOf(preferences.getString("relay", "").orEmpty())
        private set
    var hasPassword by mutableStateOf(passwordFile.exists())
        private set
    var background by mutableStateOf(
        Background.entries.firstOrNull { it.name == preferences.getString("background", null) } ?: Background.WHILE_OPEN,
    )
        private set
    var status by mutableStateOf<String?>(null)
        private set

    private val passwordFile: File get() = File(context.filesDir, "sync/password")

    val configured: Boolean get() = registry.isNotBlank() && certificate != null

    fun update(registry: String, discovery: String, relay: String) {
        this.registry = registry.trim()
        this.discovery = discovery.trim()
        this.relay = relay.trim()
        preferences.edit {
            putString("registry", this@SyncController.registry)
            putString("discovery", this@SyncController.discovery)
            putString("relay", this@SyncController.relay)
        }
        restart()
    }

    fun selectCertificate(alias: String) {
        certificate = alias
        preferences.edit { putString("certificate", alias) }
        restart()
    }

    fun setPassword(password: String) {
        passwordFile.parentFile?.mkdirs()
        passwordFile.writeText(password)
        hasPassword = true
        restart()
    }

    fun selectBackground(choice: Background) {
        background = choice
        preferences.edit { putString("background", choice.name) }
        schedule()
        applyMode()
    }

    fun schedule() {
        val work = WorkManager.getInstance(context)
        if (!configured || background == Background.ALWAYS) {
            work.cancelUniqueWork(WORK)
            return
        }
        val request = PeriodicWorkRequestBuilder<SyncWorker>(15, TimeUnit.MINUTES)
            .setConstraints(Constraints.Builder().setRequiredNetworkType(NetworkType.CONNECTED).build())
            .build()
        work.enqueueUniquePeriodicWork(WORK, ExistingPeriodicWorkPolicy.UPDATE, request)
    }

    override fun onStart(owner: LifecycleOwner) {
        visible = true
        applyMode()
    }

    override fun onStop(owner: LifecycleOwner) {
        visible = false
        applyMode()
    }

    private fun restart() {
        schedule()
        foreground?.cancel()
        foreground = null
        applyMode()
    }

    private fun applyMode() {
        val service = Intent(context, SyncService::class.java)
        if (configured && background == Background.ALWAYS) {
            context.startForegroundService(service)
        } else {
            context.stopService(service)
        }
        if (configured && visible) {
            if (foreground?.isActive != true) foreground = scope.launch { loop(FOREGROUND_INTERVAL) }
        } else {
            foreground?.cancel()
            foreground = null
            if (background != Background.ALWAYS) scope.launch { cycles.withLock { syncthing.stop() } }
        }
    }

    suspend fun loop(interval: Long) {
        while (currentCoroutineContext().isActive) {
            cycle()
            delay(interval)
        }
    }

    suspend fun cycle(): Boolean = cycles.withLock {
        if (!configured) return@withLock false
        syncthing.start()
        if (!syncthing.awaitReady()) {
            report("The sync engine did not start")
            return@withLock false
        }
        val agent = SyncAgent(
            SyncSettings(
                folder = File(context.filesDir, "memo").also { it.mkdirs() }.path,
                stateFile = File(context.filesDir, "sync/agent.json").also { it.parentFile?.mkdirs() }.path,
                syncthingUrl = syncthing.url,
                apiKey = syncthing.apiKey,
                passwordFile = passwordFile.takeIf { it.exists() }?.path,
                discovery = discovery.ifBlank { null },
                relay = relay.ifBlank { null },
            ),
            KeyChainTransport(context, registry, certificate!!),
        )
        try {
            agent.runOnce()
            delay(2000)
            if (!syncthing.running) {
                syncthing.start()
                syncthing.awaitReady()
            }
            report(null)
            true
        } catch (failure: SyncException.Failed) {
            report(failure.reason)
            false
        } finally {
            agent.close()
        }
    }

    suspend fun backgroundCycle() {
        if (!cycle()) return
        syncthing.awaitIdle(minimum = 20_000, maximum = 180_000)
        if (!visible && background != Background.ALWAYS) cycles.withLock { syncthing.stop() }
    }

    private suspend fun report(problem: String?) = withContext(Dispatchers.Main) {
        val time = LocalTime.now().format(DateTimeFormatter.ofPattern("HH:mm"))
        status = problem?.let { "Failed at $time: $it" } ?: "Up to date at $time"
    }

    companion object {
        const val WORK = "sync"
        const val FOREGROUND_INTERVAL = 60_000L
        const val SERVICE_INTERVAL = 300_000L
    }
}

class SyncWorker(context: Context, parameters: WorkerParameters) : CoroutineWorker(context, parameters) {
    override suspend fun doWork(): Result {
        applicationContext.sync.backgroundCycle()
        return Result.success()
    }
}

class SyncService : Service() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val manager = getSystemService(NotificationManager::class.java)
        manager.createNotificationChannel(NotificationChannel(CHANNEL, "Background sync", NotificationManager.IMPORTANCE_MIN))
        val notification = Notification.Builder(this, CHANNEL)
            .setSmallIcon(android.R.drawable.stat_notify_sync)
            .setContentTitle("memo stays up to date")
            .setOngoing(true)
            .build()
        startForeground(1, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE)
        scope.coroutineContext[Job]?.children?.forEach { it.cancel() }
        scope.launch { sync.loop(SyncController.SERVICE_INTERVAL) }
        return START_STICKY
    }

    override fun onDestroy() {
        scope.coroutineContext[Job]?.cancel()
        super.onDestroy()
    }

    companion object {
        const val CHANNEL = "sync"
    }
}
