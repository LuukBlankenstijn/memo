package nl.luukblankenstijn.memo

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.graphics.PathParser
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.stringPreferencesKey
import androidx.glance.GlanceId
import androidx.glance.GlanceModifier
import androidx.glance.GlanceTheme
import androidx.glance.Image
import androidx.glance.ImageProvider
import androidx.glance.action.ActionParameters
import androidx.glance.action.actionParametersOf
import androidx.glance.appwidget.action.actionStartActivity
import androidx.glance.action.clickable
import androidx.glance.appwidget.GlanceAppWidgetManager
import androidx.glance.appwidget.updateAll
import androidx.glance.appwidget.GlanceAppWidget
import androidx.glance.appwidget.GlanceAppWidgetReceiver
import androidx.glance.appwidget.action.ActionCallback
import androidx.glance.appwidget.action.actionRunCallback
import androidx.glance.appwidget.cornerRadius
import androidx.glance.appwidget.lazy.LazyColumn
import androidx.glance.appwidget.lazy.items
import androidx.glance.appwidget.provideContent
import androidx.glance.background
import androidx.glance.currentState
import androidx.glance.layout.Alignment
import androidx.glance.layout.Box
import androidx.glance.layout.Column
import androidx.glance.layout.Row
import androidx.glance.layout.Spacer
import androidx.glance.layout.fillMaxSize
import androidx.glance.layout.fillMaxWidth
import androidx.glance.layout.height
import androidx.glance.layout.padding
import androidx.glance.layout.size
import androidx.glance.layout.width
import androidx.glance.state.PreferencesGlanceStateDefinition
import androidx.glance.text.FontWeight
import androidx.glance.text.Text
import androidx.glance.text.TextStyle
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import memo.core.Priority
import memo.core.Request
import memo.core.Response
import memo.core.TodoRow
import memo.tokens.MemoIcons
import memo.tokens.Tokens

val WIDGET_WORKSPACE = stringPreferencesKey("workspace")
private val TODO_ID = ActionParameters.Key<String>("id")
private val TODO_WORKSPACE = ActionParameters.Key<String>("workspace")

fun iconBitmap(name: String, color: Int, size: Int): Bitmap {
    val bitmap = Bitmap.createBitmap(size, size, Bitmap.Config.ARGB_8888)
    val canvas = Canvas(bitmap)
    canvas.scale(size / 24f, size / 24f)
    val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = 2f
        strokeCap = Paint.Cap.ROUND
        strokeJoin = Paint.Join.ROUND
        this.color = color
    }
    MemoIcons.paths.getValue(name).forEach { canvas.drawPath(PathParser.createPathFromPathData(it), paint) }
    return bitmap
}

class TodoWidget : GlanceAppWidget() {
    override val stateDefinition = PreferencesGlanceStateDefinition

    override suspend fun provideGlance(context: Context, id: GlanceId) {
        provideContent {
            GlanceTheme {
                val workspace = currentState<Preferences>()[WIDGET_WORKSPACE]
                val todos = workspace?.let {
                    runCatching { (context.memo.handle(Request.Todos(it)) as Response.Todos).v1 }.getOrNull()
                }
                Content(context, workspace, todos?.open, todos?.mute?.label)
            }
        }
    }

    @Composable
    private fun Content(context: Context, workspace: String?, open: List<TodoRow>?, muted: String?) {
        val colors = GlanceTheme.colors
        Column(
            GlanceModifier.fillMaxSize().background(colors.widgetBackground).cornerRadius(24.dp).padding(12.dp),
        ) {
            Row(GlanceModifier.fillMaxWidth().padding(start = 6.dp, bottom = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                Column(GlanceModifier.defaultWeight().clickable(actionStartActivity(MainActivity.intent(context, workspace, null)))) {
                    Text(workspace ?: "memo", style = TextStyle(color = colors.onSurface, fontSize = 16.sp, fontWeight = FontWeight.Bold))
                    muted?.let { label ->
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Image(
                                ImageProvider(iconBitmap(Tokens.Icon.Item.muted, colors.onSurfaceVariant.getColor(context).toArgb(), 36)),
                                contentDescription = null,
                                modifier = GlanceModifier.size(12.dp),
                            )
                            Spacer(GlanceModifier.width(4.dp))
                            Text(label, maxLines = 1, style = TextStyle(color = colors.onSurfaceVariant, fontSize = 12.sp))
                        }
                    }
                }
                Box(
                    GlanceModifier.size(36.dp).cornerRadius(18.dp).background(colors.primaryContainer)
                        .clickable(actionStartActivity(CaptureActivity.intent(context, workspace))),
                    contentAlignment = Alignment.Center,
                ) {
                    Image(
                        ImageProvider(iconBitmap(Tokens.Icon.Item.add, colors.onPrimaryContainer.getColor(context).toArgb(), 48)),
                        contentDescription = "Add a todo",
                        modifier = GlanceModifier.size(20.dp),
                    )
                }
            }
            when {
                workspace == null -> Message("Long-press to pick a workspace")
                open == null -> Message("This workspace no longer exists")
                open.isEmpty() -> Message("Nothing to do")
                else -> LazyColumn(GlanceModifier.fillMaxSize().cornerRadius(16.dp)) {
                    items(open, itemId = { it.id.hashCode().toLong() }) { row -> TodoItem(context, workspace, row) }
                }
            }
        }
    }

    @Composable
    private fun Message(text: String) {
        Box(GlanceModifier.fillMaxSize(), contentAlignment = Alignment.Center) {
            Text(text, style = TextStyle(color = GlanceTheme.colors.onSurfaceVariant, fontSize = 13.sp))
        }
    }

    @Composable
    private fun TodoItem(context: Context, workspace: String, row: TodoRow) {
        val colors = GlanceTheme.colors
        val priority = when (row.priority) {
            Priority.HIGH -> colors.error
            Priority.MEDIUM -> colors.tertiary
            Priority.LOW -> colors.primary
        }
        Column {
            Row(
                GlanceModifier.fillMaxWidth().background(colors.surface).padding(vertical = 4.dp, horizontal = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Box(
                    GlanceModifier.size(40.dp).cornerRadius(20.dp).clickable(
                        actionRunCallback<CompleteTodo>(actionParametersOf(TODO_ID to row.id, TODO_WORKSPACE to workspace)),
                    ),
                    contentAlignment = Alignment.Center,
                ) {
                    Image(
                        ImageProvider(iconBitmap(Tokens.Icon.Kind.todo, priority.getColor(context).toArgb(), 48)),
                        contentDescription = "Mark as done",
                        modifier = GlanceModifier.size(20.dp),
                    )
                }
                Column(
                    GlanceModifier.defaultWeight().clickable(actionStartActivity(MainActivity.intent(context, workspace, row.id))),
                ) {
                    Text(row.text, maxLines = 2, style = TextStyle(color = colors.onSurface, fontSize = 14.sp))
                    row.due?.let { due ->
                        Text(
                            due.label,
                            style = TextStyle(
                                color = if (due.status == memo.core.DueStatus.OVERDUE) colors.error else colors.onSurfaceVariant,
                                fontSize = 12.sp,
                            ),
                        )
                    }
                }
                Spacer(GlanceModifier.width(8.dp))
            }
            Spacer(GlanceModifier.height(2.dp))
        }
    }
}

class CompleteTodo : ActionCallback {
    override suspend fun onAction(context: Context, glanceId: GlanceId, parameters: ActionParameters) {
        val workspace = parameters[TODO_WORKSPACE] ?: return
        val id = parameters[TODO_ID] ?: return
        runCatching { context.memo.handle(Request.Complete(workspace, id)) }
        TodoWidget().update(context, glanceId)
    }
}

class TodoWidgetReceiver : GlanceAppWidgetReceiver() {
    override val glanceAppWidget = TodoWidget()
}

object Widgets {
    suspend fun refresh(context: Context) {
        TodoWidget().updateAll(context)
        schedule(context)
    }

    suspend fun schedule(context: Context) {
        val shown = GlanceAppWidgetManager(context).getGlanceIds(TodoWidget::class.java).isNotEmpty()
        val next = if (shown) {
            runCatching { (context.memo.handle(Request.Workspaces) as Response.Workspaces).v1.nextChange }.getOrNull()
        } else {
            null
        }
        val wake = PendingIntent.getBroadcast(
            context,
            0,
            Intent(context, WidgetRefreshReceiver::class.java),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        wakeAt(context, wake, next)
    }
}

class WidgetRefreshReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val pending = goAsync()
        CoroutineScope(Dispatchers.IO).launch {
            Widgets.refresh(context)
            pending.finish()
        }
    }
}
