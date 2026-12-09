package nl.luukblankenstijn.memo

import android.appwidget.AppWidgetManager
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
