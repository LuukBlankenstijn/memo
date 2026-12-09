package nl.luukblankenstijn.memo

import android.os.Build
import android.Manifest
import android.app.AlarmManager
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TimePicker
import androidx.compose.material3.TimePickerDialog
import androidx.compose.material3.rememberTimePickerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import memo.core.Request
import memo.core.Response
import memo.tokens.Tokens

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ReminderSettingsSection(model: MemoViewModel) {
    val context = LocalContext.current
    val time = rememberResponse<Response.Settings>(model, Request.Settings)?.v1?.reminderTime
    var picking by remember { mutableStateOf(false) }
    var notifications by remember {
        mutableStateOf(context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED)
    }
    val permission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { notifications = it }
    val exact = context.getSystemService(AlarmManager::class.java).canScheduleExactAlarms()

    Column(verticalArrangement = Arrangement.spacedBy(Tokens.Size.Space.sm.dp)) {
        Text("Reminders", style = MaterialTheme.typography.titleMedium)
        Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Size.Space.sm.dp)) {
            Pill(false, { picking = true }) {
                MemoIcon(Tokens.Icon.Ui.overdue, null, size = 16.dp)
                PillText("Due dates without a time: ${time ?: "…"}", false)
            }
        }
        if (!notifications) {
            Pill(false, { permission.launch(Manifest.permission.POST_NOTIFICATIONS) }) {
                PillText("Allow notifications", false)
            }
        }
        if (!exact) {
            Pill(false, {
                context.startActivity(
                    Intent(Settings.ACTION_REQUEST_SCHEDULE_EXACT_ALARM, Uri.parse("package:${context.packageName}")),
                )
            }) { PillText("Allow exact reminder times", false) }
            Text(
                "Without this, reminders can arrive a few minutes late.",
                style = MaterialTheme.typography.bodySmall,
                color = Tokens.Color.Text.secondary.color(),
            )
        }
    }

    if (picking) {
        val (hour, minute) = (time ?: "09:00").split(":").map { it.toInt() }
        val state = rememberTimePickerState(hour, minute, is24Hour = true)
        TimePickerDialog(
            onDismissRequest = { picking = false },
            title = { Text("Reminder time") },
            confirmButton = {
                TextButton(onClick = {
                    picking = false
                    model.send(Request.SetReminderTime("%02d:%02d".format(state.hour, state.minute)))
                }) { Text("Set") }
            },
            dismissButton = { TextButton(onClick = { picking = false }) { Text("Cancel") } },
        ) { TimePicker(state) }
    }
}

@Composable
fun UpdateSettingsSection() {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    Column(verticalArrangement = Arrangement.spacedBy(Tokens.Size.Space.sm.dp)) {
        Text("memo ${Updater.current}", style = MaterialTheme.typography.titleMedium)
        Updater.status?.let { Text(it, style = MaterialTheme.typography.bodySmall, color = Tokens.Color.Text.secondary.color()) }
        Pill(false, { scope.launch { Updater.update(context) } }) { PillText("Check for updates", false) }
    }
}

@Composable
fun AgendaSettingsSection(model: MemoViewModel) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val workspaces = rememberResponse<Response.Workspaces>(model, Request.Workspaces)?.v1?.workspaces.orEmpty()
    val permission = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { granted ->
        if (granted.values.all { it }) scope.launch(Dispatchers.IO) { Agenda.setEnabled(context, true) }
    }
    Column(verticalArrangement = Arrangement.spacedBy(Tokens.Size.Space.sm.dp)) {
        Text("Agenda", style = MaterialTheme.typography.titleMedium)
        Text(
            "Show todos with a due date in your calendar app, one calendar per workspace.",
            style = MaterialTheme.typography.bodySmall,
            color = Tokens.Color.Text.secondary.color(),
        )
        Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Size.Space.sm.dp)) {
            Pill(!Agenda.enabled, { scope.launch(Dispatchers.IO) { Agenda.setEnabled(context, false) } }) { PillText("Off", !Agenda.enabled) }
            Pill(Agenda.enabled, {
                if (Agenda.permitted(context)) {
                    scope.launch(Dispatchers.IO) { Agenda.setEnabled(context, true) }
                } else {
                    permission.launch(arrayOf(Manifest.permission.READ_CALENDAR, Manifest.permission.WRITE_CALENDAR))
                }
            }) { PillText("On", Agenda.enabled) }
        }
        if (Agenda.enabled) {
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(Tokens.Size.Space.sm.dp),
                verticalArrangement = Arrangement.spacedBy(Tokens.Size.Space.sm.dp),
            ) {
                workspaces.forEach { workspace ->
                    val shown = workspace.name !in Agenda.hidden
                    Pill(shown, { scope.launch(Dispatchers.IO) { Agenda.setShown(context, workspace.name, !shown) } }) {
                        if (shown) MemoIcon(Tokens.Icon.Action.complete, null, MaterialTheme.colorScheme.onSecondaryContainer, 16.dp)
                        PillText(workspace.name, shown)
                    }
                }
            }
        }
    }
}

@Composable
fun HomeScreenSettingsSection(model: MemoViewModel) {
    val context = LocalContext.current
    var refused by remember { mutableStateOf(false) }
    Column(verticalArrangement = Arrangement.spacedBy(Tokens.Size.Space.sm.dp)) {
        Text("Home screen", style = MaterialTheme.typography.titleMedium)
        Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Size.Space.sm.dp)) {
            Pill(false, { refused = !HomeScreen.pinWidget(context, model.workspace) }) {
                PillText(model.workspace?.let { "Add $it widget" } ?: "Add widget", false)
            }
            if (Build.VERSION.SDK_INT >= 33) {
                Pill(false, { HomeScreen.addTile(context) }) { PillText("Add quick settings tile", false) }
            }
        }
        if (refused) {
            Text(
                "Your launcher does not let apps add widgets. Long-press the home screen and add the memo widget from Widgets.",
                style = MaterialTheme.typography.bodySmall,
                color = Tokens.Color.Text.secondary.color(),
            )
        }
    }
}
