package nl.luukblankenstijn.memo

import android.app.Application
import android.content.Context
import androidx.glance.appwidget.updateAll
import androidx.lifecycle.ProcessLifecycleOwner
import java.io.File
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import memo.core.Changes
import memo.ffi.Memo
import memo.ffi.MemoException
import memo.ffi.WatchHandle
import memo.ffi.WatchListener

class MemoApplication : Application() {
    lateinit var memo: Memo
        private set
    lateinit var sync: SyncController
        private set
    private lateinit var widgets: WatchHandle
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)

    override fun onCreate() {
        super.onCreate()
        memo = Memo.open(File(filesDir, "memo").also { it.mkdirs() }.path)
        widgets = memo.watch(object : WatchListener {
            override fun onChanges(changes: Changes) {
                scope.launch {
                    TodoWidget().updateAll(this@MemoApplication)
                    Reminders.refresh(this@MemoApplication)
                    Agenda.sync(this@MemoApplication)
                }
            }

            override fun onError(error: MemoException) {}
        })
        sync = SyncController(this)
        ProcessLifecycleOwner.get().lifecycle.addObserver(sync)
        sync.schedule()
        Agenda.load(this)
        scope.launch {
            Reminders.refresh(this@MemoApplication)
            Agenda.sync(this@MemoApplication)
        }
        if (!BuildConfig.DEBUG) scope.launch { Updater.daily(this@MemoApplication) }
    }
}

val Context.memo: Memo get() = (applicationContext as MemoApplication).memo

val Context.sync: SyncController get() = (applicationContext as MemoApplication).sync
