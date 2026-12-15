package nl.luukblankenstijn.memo

import android.app.AlarmManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import androidx.core.content.edit
import java.time.LocalDateTime
import java.time.ZoneId
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import memo.core.Reminder
import memo.core.Request
import memo.core.Response

object Reminders {
    private const val CHANNEL = "reminders"
    private const val NOTIFIED = "notified"

    @Synchronized
    fun refresh(context: Context) {
        val reminders = runCatching { (context.memo.handle(Request.Reminders) as Response.Reminders).v1 }.getOrNull() ?: return
        val manager = context.getSystemService(NotificationManager::class.java)
        manager.createNotificationChannel(NotificationChannel(CHANNEL, "Reminders", NotificationManager.IMPORTANCE_HIGH))
        val preferences = context.getSharedPreferences("reminders", Context.MODE_PRIVATE)
        val notified = preferences.getStringSet(NOTIFIED, emptySet()).orEmpty()
        val active = reminders.active.associateBy { it.key }
        (notified - active.keys).forEach { manager.cancel(it, 0) }
        (active.keys - notified).forEach { key -> manager.notify(key, 0, notification(context, active.getValue(key))) }
        preferences.edit { putStringSet(NOTIFIED, active.keys) }
        schedule(context, reminders.next)
    }

    private fun notification(context: Context, reminder: Reminder): Notification {
        val builder = Notification.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_reminder)
            .setContentTitle(reminder.text)
            .setContentText("${reminder.workspace} · ${reminder.due.label}")
            .setCategory(Notification.CATEGORY_REMINDER)
            .setContentIntent(
                PendingIntent.getActivity(
                    context,
                    reminder.key.hashCode(),
                    MainActivity.intent(context, reminder.workspace, reminder.id),
                    PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
                ),
            )
            .addAction(Notification.Action.Builder(null, "Done", action(context, reminder, ReminderReceiver.DONE, null)).build())
        reminder.snoozeOptions.take(2).forEach { option ->
            builder.addAction(
                Notification.Action.Builder(null, option.label, action(context, reminder, ReminderReceiver.SNOOZE, option.until)).build(),
            )
        }
        return builder.build()
    }

    private fun action(context: Context, reminder: Reminder, action: String, until: String?): PendingIntent =
        PendingIntent.getBroadcast(
            context,
            (reminder.key + action + until.orEmpty()).hashCode(),
            Intent(context, ReminderReceiver::class.java)
                .setAction(action)
                .putExtra(ReminderReceiver.WORKSPACE, reminder.workspace)
                .putExtra(ReminderReceiver.ID, reminder.id)
                .putExtra(ReminderReceiver.UNTIL, until),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )

    private fun schedule(context: Context, next: String?) {
        val wake = PendingIntent.getBroadcast(
            context,
            0,
            Intent(context, ReminderReceiver::class.java).setAction(ReminderReceiver.FIRE),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        wakeAt(context, wake, next)
    }
}

fun wakeAt(context: Context, wake: PendingIntent, next: String?) {
    val alarms = context.getSystemService(AlarmManager::class.java)
    if (next == null) {
        alarms.cancel(wake)
        return
    }
    val at = LocalDateTime.parse(next).atZone(ZoneId.systemDefault()).toInstant().toEpochMilli()
    if (alarms.canScheduleExactAlarms()) {
        alarms.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, wake)
    } else {
        alarms.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, wake)
    }
}

class ReminderReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val workspace = intent.getStringExtra(WORKSPACE)
        val id = intent.getStringExtra(ID)
        val request = when (intent.action) {
            DONE -> if (workspace != null && id != null) Request.Complete(workspace, id) else null
            SNOOZE -> intent.getStringExtra(UNTIL)?.let { until ->
                if (workspace != null && id != null) Request.Snooze(workspace, id, until) else null
            }
            else -> null
        }
        request?.let { runCatching { context.memo.handle(it) } }
        Reminders.refresh(context)
    }

    companion object {
        const val FIRE = "nl.luukblankenstijn.memo.REMINDER"
        const val DONE = "nl.luukblankenstijn.memo.DONE"
        const val SNOOZE = "nl.luukblankenstijn.memo.SNOOZE"
        const val WORKSPACE = "workspace"
        const val ID = "id"
        const val UNTIL = "until"
    }
}

class ClockReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        Reminders.refresh(context)
        val pending = goAsync()
        CoroutineScope(Dispatchers.IO).launch {
            Widgets.refresh(context)
            pending.finish()
        }
    }
}
