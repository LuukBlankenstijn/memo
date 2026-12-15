package nl.luukblankenstijn.memo

import android.app.PendingIntent
import android.app.StatusBarManager
import android.appwidget.AppWidgetManager
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.graphics.drawable.Icon
import android.os.Build
import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.glance.appwidget.GlanceAppWidgetManager
import androidx.glance.appwidget.state.updateAppWidgetState
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import memo.core.Request
import memo.core.Response
import memo.tokens.Tokens

class WidgetSetupActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        val widgetId = intent.getIntExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, AppWidgetManager.INVALID_APPWIDGET_ID)
        val result = Intent().putExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, widgetId)
        setResult(RESULT_CANCELED, result)
        val workspaces = (memo.handle(Request.Workspaces) as Response.Workspaces).v1.workspaces.map { it.name }
        setContent {
            MemoTheme(savedPalette(), savedAppearance().isDark()) {
                val scope = rememberCoroutineScope()
                Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.surface) {
                    Column(
                        Modifier.safeDrawingPadding().padding(Tokens.Size.Space.xl.dp),
                        verticalArrangement = Arrangement.spacedBy(Tokens.Size.Space.md.dp),
                    ) {
                        Text("Show which workspace?", style = MaterialTheme.typography.titleLarge)
                        if (workspaces.isEmpty()) Text("Create a workspace in memo first.")
                        workspaces.forEach { name ->
                            Pill(false, {
                                scope.launch {
                                    val glanceId = GlanceAppWidgetManager(this@WidgetSetupActivity).getGlanceIdBy(widgetId)
                                    updateAppWidgetState(this@WidgetSetupActivity, glanceId) { it[WIDGET_WORKSPACE] = name }
                                    TodoWidget().update(this@WidgetSetupActivity, glanceId)
                                    Widgets.schedule(this@WidgetSetupActivity)
                                    setResult(RESULT_OK, result)
                                    finish()
                                }
                            }) { PillText(name, false) }
                        }
                    }
                }
            }
        }
    }
}

object HomeScreen {
    fun pinWidget(context: Context, workspace: String?): Boolean {
        val manager = context.getSystemService(AppWidgetManager::class.java)
        if (!manager.isRequestPinAppWidgetSupported) return false
        val callback = PendingIntent.getBroadcast(
            context,
            0,
            Intent(context, WidgetPinnedReceiver::class.java).putExtra(EXTRA_WORKSPACE, workspace),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_MUTABLE,
        )
        return manager.requestPinAppWidget(ComponentName(context, TodoWidgetReceiver::class.java), null, callback)
    }

    fun addTile(context: Context) {
        if (Build.VERSION.SDK_INT < 33) return
        context.getSystemService(StatusBarManager::class.java).requestAddTileService(
            ComponentName(context, CaptureTile::class.java),
            "New todo",
            Icon.createWithResource(context, R.drawable.ic_add),
            context.mainExecutor,
        ) {}
    }

    const val EXTRA_WORKSPACE = "workspace"
}

class WidgetPinnedReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val widgetId = intent.getIntExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, AppWidgetManager.INVALID_APPWIDGET_ID)
        val workspace = intent.getStringExtra(HomeScreen.EXTRA_WORKSPACE)
        if (widgetId == AppWidgetManager.INVALID_APPWIDGET_ID || workspace == null) return
        val pending = goAsync()
        CoroutineScope(Dispatchers.IO).launch {
            val glanceId = GlanceAppWidgetManager(context).getGlanceIdBy(widgetId)
            updateAppWidgetState(context, glanceId) { it[WIDGET_WORKSPACE] = workspace }
            TodoWidget().update(context, glanceId)
            Widgets.schedule(context)
            pending.finish()
        }
    }
}
