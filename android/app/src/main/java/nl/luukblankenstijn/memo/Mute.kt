package nl.luukblankenstijn.memo

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TimePicker
import androidx.compose.material3.TimePickerDialog
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.material3.rememberTimePickerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import java.time.Duration
import java.time.LocalDateTime
import kotlinx.coroutines.delay
import memo.core.Day
import memo.core.MuteView
import memo.core.Request
import memo.core.Response
import memo.tokens.Tokens

private val durationUnits = listOf("m" to "Minutes", "h" to "Hours", "d" to "Days", "w" to "Weeks")

fun Day.label() = name.lowercase().replaceFirstChar(Char::titlecase)

@Composable
fun RefreshAt(model: MemoViewModel, next: String?) {
    LaunchedEffect(next) {
        val at = LocalDateTime.parse(next ?: return@LaunchedEffect)
        while (LocalDateTime.now() < at) {
            delay(Duration.between(LocalDateTime.now(), at).toMillis().coerceIn(1, 60_000))
        }
        model.changed()
    }
}

@Composable
fun MutedIndicator(label: String) {
    Row(
        Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        MemoIcon(Tokens.Icon.Item.muted, null, Tokens.Color.Text.secondary.color(), 16.dp)
        Text(label, style = MaterialTheme.typography.labelLarge, color = Tokens.Color.Text.secondary.color())
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun MuteSheet(model: MemoViewModel, workspace: String, onDismiss: () -> Unit) {
    val mute = rememberResponse<Response.Workspaces>(model, Request.Workspaces)?.v1?.workspaces
        ?.firstOrNull { it.name == workspace }?.mute
    var custom by remember { mutableStateOf(false) }
    var activeHours by remember { mutableStateOf(false) }
    val space = Tokens.Size.Space
    fun muteUntil(until: String) {
        onDismiss()
        model.send(Request.Mute(workspace, until))
    }

    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
        containerColor = MaterialTheme.colorScheme.surfaceContainerLow,
    ) {
        if (mute == null) return@ModalBottomSheet
        Column(
            Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).imePadding()
                .padding(horizontal = space.xl.dp).padding(bottom = space.xl.dp),
            verticalArrangement = Arrangement.spacedBy(space.lg.dp),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(space.sm.dp)) {
                MemoIcon(if (mute.muted) Tokens.Icon.Item.muted else Tokens.Icon.Ui.unmute, null, size = 20.dp)
                Text(mute.label ?: "Not muted", style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f))
                if (mute.muted) {
                    Pill(false, {
                        onDismiss()
                        model.send(Request.Unmute(workspace))
                    }) {
                        MemoIcon(Tokens.Icon.Ui.unmute, null, size = 16.dp)
                        PillText("Unmute", false)
                    }
                }
            }
            Section("Mute $workspace") {
                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(space.sm.dp),
                    verticalArrangement = Arrangement.spacedBy(space.sm.dp),
                ) {
                    mute.options.forEach { option ->
                        Pill(false, { muteUntil(option.until) }) {
                            MemoIcon(Tokens.Icon.Ui.mute, null, size = 16.dp)
                            PillText(option.label, false)
                        }
                    }
                    Pill(false, { custom = true }) { PillText("Custom…", false) }
                }
            }
            Section("Active hours") {
                Pill(mute.schedule != null, { activeHours = true }) {
                    MemoIcon(Tokens.Icon.Ui.activeHours, null, size = 16.dp)
                    PillText(mute.schedule?.label ?: "Always", mute.schedule != null)
                }
            }
        }
    }

    if (custom) CustomMuteDialog({ custom = false }, ::muteUntil)
    if (activeHours && mute != null) {
        ActiveHoursDialog(mute, { activeHours = false }) { days, hours ->
            activeHours = false
            model.send(Request.SetMuteSchedule(workspace, days, hours))
        }
    }
}

@Composable
private fun CustomMuteDialog(onDismiss: () -> Unit, onMute: (String) -> Unit) {
    var amount by remember { mutableStateOf("") }
    var unit by remember { mutableStateOf("h") }
    var pickingDay by remember { mutableStateOf(false) }
    var pickedDay by remember { mutableStateOf<String?>(null) }
    val valid = amount.toIntOrNull()?.let { it in 1..9999 } == true

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Mute for") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(Tokens.Size.Space.md.dp)) {
                OutlinedTextField(
                    value = amount,
                    onValueChange = { amount = it.filter(Char::isDigit).take(4) },
                    singleLine = true,
                    shape = RoundedCornerShape(14.dp),
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                )
                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(Tokens.Size.Space.sm.dp),
                    verticalArrangement = Arrangement.spacedBy(Tokens.Size.Space.sm.dp),
                ) {
                    durationUnits.forEach { (suffix, label) ->
                        Pill(unit == suffix, { unit = suffix }) { PillText(label, unit == suffix) }
                    }
                }
                Pill(false, { pickingDay = true }) {
                    MemoIcon(Tokens.Icon.Action.setDue, null, size = 16.dp)
                    PillText("Until a date…", false)
                }
            }
        },
        confirmButton = {
            TextButton(onClick = {
                onDismiss()
                onMute("$amount$unit")
            }, enabled = valid) { Text("Mute") }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel") } },
    )

    if (pickingDay) DayPicker(null, "Next", { pickingDay = false }) { pickedDay = it }
    pickedDay?.let { day ->
        TimeDialog("Until", "00:00", { pickedDay = null }) { time ->
            onDismiss()
            onMute("${day}T$time")
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun TimeDialog(title: String, initial: String, onDismiss: () -> Unit, onPick: (String) -> Unit) {
    val (hour, minute) = initial.split(":").map { it.toInt() }
    val state = rememberTimePickerState(hour, minute, is24Hour = true)
    TimePickerDialog(
        onDismissRequest = onDismiss,
        title = { Text(title) },
        confirmButton = {
            TextButton(onClick = {
                onDismiss()
                onPick("%02d:%02d".format(state.hour, state.minute))
            }) { Text("Set") }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel") } },
    ) { TimePicker(state) }
}

@Composable
private fun ActiveHoursDialog(mute: MuteView, onDismiss: () -> Unit, onSave: (List<Day>?, String?) -> Unit) {
    val schedule = mute.schedule
    var days by remember { mutableStateOf(schedule?.days?.toSet() ?: Day.entries.toSet()) }
    val range = schedule?.hours?.split("-")
    var allDay by remember { mutableStateOf(range == null) }
    var start by remember { mutableStateOf(range?.get(0) ?: "08:00") }
    var end by remember { mutableStateOf(range?.get(1) ?: "18:00") }
    var picking by remember { mutableStateOf<String?>(null) }
    val valid = days.isNotEmpty() && (allDay || start != end)

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Active hours") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(Tokens.Size.Space.md.dp)) {
                Text(
                    "Notify only on these days and hours; muted at all other times.",
                    style = MaterialTheme.typography.bodyMedium,
                    color = Tokens.Color.Text.secondary.color(),
                )
                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(Tokens.Size.Space.sm.dp),
                    verticalArrangement = Arrangement.spacedBy(Tokens.Size.Space.sm.dp),
                ) {
                    Day.entries.forEach { day ->
                        val selected = day in days
                        Pill(selected, { days = if (selected) days - day else days + day }) { PillText(day.label(), selected) }
                    }
                }
                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(Tokens.Size.Space.sm.dp),
                    verticalArrangement = Arrangement.spacedBy(Tokens.Size.Space.sm.dp),
                ) {
                    Pill(allDay, { allDay = true }) { PillText("All day", allDay) }
                    Pill(!allDay, { allDay = false }) {
                        MemoIcon(Tokens.Icon.Ui.activeHours, null, size = 16.dp)
                        PillText("Hours", !allDay)
                    }
                }
                if (!allDay) {
                    Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Size.Space.sm.dp)) {
                        Pill(false, { picking = "start" }) { PillText("From $start", false) }
                        Pill(false, { picking = "end" }) { PillText("To $end", false) }
                    }
                }
            }
        },
        confirmButton = {
            TextButton(onClick = {
                onSave(
                    days.takeIf { it.size < Day.entries.size }?.let { selected -> Day.entries.filter { it in selected } },
                    if (allDay) null else "$start-$end",
                )
            }, enabled = valid) { Text("Save") }
        },
        dismissButton = {
            Row {
                if (schedule != null) {
                    TextButton(onClick = { onSave(null, null) }) { Text("Remove", color = MaterialTheme.colorScheme.error) }
                }
                TextButton(onClick = onDismiss) { Text("Cancel") }
            }
        },
    )

    when (picking) {
        "start" -> TimeDialog("From", start, { picking = null }) { start = it }
        "end" -> TimeDialog("To", end, { picking = null }) { end = it }
    }
}
