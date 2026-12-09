package nl.luukblankenstijn.memo

import android.Manifest
import android.content.ContentProviderOperation
import android.content.ContentValues
import android.content.Context
import android.content.pm.PackageManager
import android.net.Uri
import android.provider.CalendarContract.Calendars
import android.provider.CalendarContract.Events
import android.provider.CalendarContract
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.edit
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.ZoneId
import java.time.ZoneOffset
import memo.core.Request
import memo.core.Response
import memo.core.TodoRow

object Agenda {
    private const val ACCOUNT = "memo"
    private const val ACCOUNT_TYPE = CalendarContract.ACCOUNT_TYPE_LOCAL
    private const val TIMED_MINUTES = 15L
    private val colors = listOf(0xFF4E70C2, 0xFFE55561, 0xFF4C663B, 0xFF85539C, 0xFFD08A2E, 0xFF2E8C8C).map { it.toInt() }

    var enabled by mutableStateOf(false)
        private set
    var hidden by mutableStateOf(emptySet<String>())
        private set

    fun load(context: Context) {
        val preferences = context.getSharedPreferences("agenda", Context.MODE_PRIVATE)
        enabled = preferences.getBoolean("enabled", false) && permitted(context)
        hidden = preferences.getStringSet("hidden", emptySet()).orEmpty()
    }

    fun permitted(context: Context) = listOf(Manifest.permission.READ_CALENDAR, Manifest.permission.WRITE_CALENDAR)
        .all { context.checkSelfPermission(it) == PackageManager.PERMISSION_GRANTED }

    fun setEnabled(context: Context, on: Boolean) {
        enabled = on && permitted(context)
        context.getSharedPreferences("agenda", Context.MODE_PRIVATE).edit { putBoolean("enabled", enabled) }
        sync(context)
    }

    fun setShown(context: Context, workspace: String, shown: Boolean) {
        hidden = if (shown) hidden - workspace else hidden + workspace
        context.getSharedPreferences("agenda", Context.MODE_PRIVATE).edit { putStringSet("hidden", hidden) }
        sync(context)
    }

    @Synchronized
    fun sync(context: Context) {
        if (!permitted(context)) return
        val resolver = context.contentResolver
        val calendars = calendars(context)
        if (!enabled) {
            calendars.values.forEach { resolver.delete(adapter(Calendars.CONTENT_URI), "${Calendars._ID} = ?", arrayOf("$it")) }
            return
        }
        val workspaces = runCatching { (context.memo.handle(Request.Workspaces) as Response.Workspaces).v1.workspaces.map { it.name } }
            .getOrNull() ?: return
        val shown = workspaces.filter { it !in hidden }
        (calendars.keys - shown.toSet()).forEach { name ->
            resolver.delete(adapter(Calendars.CONTENT_URI), "${Calendars._ID} = ?", arrayOf("${calendars.getValue(name)}"))
        }
        shown.forEachIndexed { index, workspace ->
            val calendar = calendars[workspace] ?: create(context, workspace, colors[index % colors.size])
            val todos = runCatching { (context.memo.handle(Request.Todos(workspace)) as Response.Todos).v1.open }.getOrNull() ?: return@forEachIndexed
            events(context, calendar, todos.filter { it.due != null })
        }
    }

    private fun events(context: Context, calendar: Long, todos: List<TodoRow>) {
        val resolver = context.contentResolver
        val existing = mutableMapOf<String, Long>()
        resolver.query(
            adapter(Events.CONTENT_URI),
            arrayOf(Events._ID, Events._SYNC_ID),
            "${Events.CALENDAR_ID} = ?",
            arrayOf("$calendar"),
            null,
        )?.use { cursor ->
            while (cursor.moveToNext()) existing[cursor.getString(1)] = cursor.getLong(0)
        }
        val operations = ArrayList<ContentProviderOperation>()
        todos.forEach { todo ->
            val values = values(calendar, todo)
            val id = existing.remove(todo.id)
            operations += if (id == null) {
                ContentProviderOperation.newInsert(adapter(Events.CONTENT_URI)).withValues(values).build()
            } else {
                ContentProviderOperation.newUpdate(adapter(Events.CONTENT_URI))
                    .withSelection("${Events._ID} = ?", arrayOf("$id")).withValues(values).build()
            }
        }
        existing.values.forEach { id ->
            operations += ContentProviderOperation.newDelete(adapter(Events.CONTENT_URI))
                .withSelection("${Events._ID} = ?", arrayOf("$id")).build()
        }
        if (operations.isNotEmpty()) resolver.applyBatch(CalendarContract.AUTHORITY, operations)
    }

    private fun values(calendar: Long, todo: TodoRow) = ContentValues().apply {
        val due = todo.due!!.value
        put(Events.CALENDAR_ID, calendar)
        put(Events._SYNC_ID, todo.id)
        put(Events.TITLE, todo.text)
        if (due.length == 10) {
            val start = LocalDate.parse(due).atStartOfDay(ZoneOffset.UTC).toInstant().toEpochMilli()
            put(Events.ALL_DAY, 1)
            put(Events.EVENT_TIMEZONE, "UTC")
            put(Events.DTSTART, start)
            put(Events.DTEND, start + 24 * 60 * 60 * 1000L)
        } else {
            val start = LocalDateTime.parse(due).atZone(ZoneId.systemDefault())
            put(Events.ALL_DAY, 0)
            put(Events.EVENT_TIMEZONE, ZoneId.systemDefault().id)
            put(Events.DTSTART, start.toInstant().toEpochMilli())
            put(Events.DTEND, start.plusMinutes(TIMED_MINUTES).toInstant().toEpochMilli())
        }
        put(Events.HAS_ALARM, 0)
    }

    private fun calendars(context: Context): Map<String, Long> {
        val result = mutableMapOf<String, Long>()
        context.contentResolver.query(
            adapter(Calendars.CONTENT_URI),
            arrayOf(Calendars._ID, Calendars.NAME),
            "${Calendars.ACCOUNT_NAME} = ? AND ${Calendars.ACCOUNT_TYPE} = ?",
            arrayOf(ACCOUNT, ACCOUNT_TYPE),
            null,
        )?.use { cursor ->
            while (cursor.moveToNext()) result[cursor.getString(1)] = cursor.getLong(0)
        }
        return result
    }

    private fun create(context: Context, workspace: String, color: Int): Long {
        val values = ContentValues().apply {
            put(Calendars.ACCOUNT_NAME, ACCOUNT)
            put(Calendars.ACCOUNT_TYPE, ACCOUNT_TYPE)
            put(Calendars.NAME, workspace)
            put(Calendars.CALENDAR_DISPLAY_NAME, "memo · $workspace")
            put(Calendars.CALENDAR_COLOR, color)
            put(Calendars.CALENDAR_ACCESS_LEVEL, Calendars.CAL_ACCESS_READ)
            put(Calendars.OWNER_ACCOUNT, ACCOUNT)
            put(Calendars.VISIBLE, 1)
            put(Calendars.SYNC_EVENTS, 1)
        }
        val uri = context.contentResolver.insert(adapter(Calendars.CONTENT_URI), values)!!
        return uri.lastPathSegment!!.toLong()
    }

    private fun adapter(uri: Uri): Uri = uri.buildUpon()
        .appendQueryParameter(CalendarContract.CALLER_IS_SYNCADAPTER, "true")
        .appendQueryParameter(Calendars.ACCOUNT_NAME, ACCOUNT)
        .appendQueryParameter(Calendars.ACCOUNT_TYPE, ACCOUNT_TYPE)
        .build()
}
