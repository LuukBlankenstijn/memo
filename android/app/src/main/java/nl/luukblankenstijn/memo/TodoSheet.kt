package nl.luukblankenstijn.memo

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.DatePicker
import androidx.compose.material3.DatePickerDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TimePicker
import androidx.compose.material3.rememberDatePickerState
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
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp
import java.time.Instant
import java.time.LocalDate
import java.time.LocalTime
import java.time.ZoneOffset
import memo.core.Action
import memo.core.Kind
import memo.core.Priority
import memo.core.Request
import memo.core.Response
import memo.core.TodoDetail
import memo.tokens.Tokens

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TodoSheet(model: MemoViewModel, open: OpenTodo) {
    val detail = rememberResponse<Response.Todo>(model, Request.Todo(open.workspace, open.id))?.v1
    ModalBottomSheet(
        onDismissRequest = { model.todo = null },
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
        containerColor = MaterialTheme.colorScheme.surfaceContainerLow,
    ) {
        if (detail != null) TodoDetailContent(model, detail)
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TodoDetailContent(model: MemoViewModel, detail: TodoDetail) {
    val row = detail.row
    val workspace = detail.workspace
    val scheme = MaterialTheme.colorScheme
    var text by remember(row.id) { mutableStateOf(row.text) }
    var details by remember(row.id) { mutableStateOf(detail.details) }
    LaunchedEffect(row.text) { text = row.text }
    LaunchedEffect(detail.details) { details = detail.details }
    var editingDetails by remember(row.id) { mutableStateOf(false) }
    val showEditor = editingDetails || detail.details.isEmpty()
    val edited = text.trim() != row.text || details != detail.details
    var pickingDue by remember { mutableStateOf(false) }
    var pickedDay by remember { mutableStateOf<String?>(null) }
    var pickingShowFrom by remember { mutableStateOf(false) }
    var deleting by remember { mutableStateOf(false) }
    var moving by remember { mutableStateOf(false) }
    val space = Tokens.Size.Space

    Column(
        Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).imePadding()
            .padding(horizontal = space.xl.dp).padding(bottom = space.xl.dp),
        verticalArrangement = Arrangement.spacedBy(space.lg.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(space.sm.dp)) {
            StatusPill(workspace, Tokens.Color.Text.secondary.color())
            Spacer(Modifier.weight(1f))
            MemoIconButton(Tokens.Icon.Action.moveWorkspace, "Move to workspace") { moving = true }
            MemoIconButton(Tokens.Icon.Action.delete, "Delete", scheme.error) { deleting = true }
        }

        BasicTextField(
            value = text,
            onValueChange = { text = it },
            textStyle = MaterialTheme.typography.headlineSmall.copy(
                color = if (row.done) Tokens.Color.Text.done.color() else scheme.onSurface,
                textDecoration = if (row.done) TextDecoration.LineThrough else null,
            ),
            cursorBrush = SolidColor(scheme.primary),
            keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences),
            modifier = Modifier.fillMaxWidth(),
        )
        Box(
            Modifier.fillMaxWidth().heightIn(min = 96.dp).clip(RoundedCornerShape(16.dp))
                .background(scheme.surfaceContainer)
                .clickable(enabled = !showEditor) { editingDetails = true }
                .padding(space.md.dp),
        ) {
            if (showEditor) {
                if (details.isEmpty()) {
                    Row(horizontalArrangement = Arrangement.spacedBy(space.sm.dp), verticalAlignment = Alignment.CenterVertically) {
                        MemoIcon(Tokens.Icon.Item.details, null, size = 16.dp)
                        Text("Add details (Markdown)", color = scheme.onSurfaceVariant, style = MaterialTheme.typography.bodyLarge)
                    }
                }
                BasicTextField(
                    value = details,
                    onValueChange = { details = it },
                    textStyle = MaterialTheme.typography.bodyLarge.copy(color = scheme.onSurface),
                    cursorBrush = SolidColor(scheme.primary),
                    keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences),
                    modifier = Modifier.fillMaxWidth(),
                )
            } else {
                Column(verticalArrangement = Arrangement.spacedBy(space.sm.dp)) {
                    Blocks(detail.detailsBlocks) { index, checked ->
                        model.send(Request.SetCheck(workspace, Kind.TODO, row.id, index, checked))
                    }
                }
            }
        }
        if (edited || editingDetails) {
            Row(horizontalArrangement = Arrangement.spacedBy(space.sm.dp), verticalAlignment = Alignment.CenterVertically) {
                Button(
                    enabled = text.isNotBlank(),
                    onClick = { model.send(Request.EditTodo(workspace, row.id, text.trim(), details)) { editingDetails = false } },
                ) { Text("Save") }
                Box(
                    Modifier.size(40.dp).clip(CircleShape).background(scheme.surfaceContainerHigh).clickable {
                        text = row.text
                        details = detail.details
                        editingDetails = false
                    },
                    contentAlignment = Alignment.Center,
                ) { MemoIcon(Tokens.Icon.Ui.close, "Cancel", size = 18.dp) }
            }
        }

        Section("Priority") {
            Row(horizontalArrangement = Arrangement.spacedBy(space.sm.dp)) {
                listOf(Priority.LOW, Priority.MEDIUM, Priority.HIGH).forEach { priority ->
                    val selected = row.priority == priority
                    Pill(selected, { model.send(Request.SetPriority(workspace, row.id, priority)) }) {
                        PriorityChip(priority.role().color(), 12.dp)
                        PillText(priority.label(), selected)
                    }
                }
            }
        }

        Section("Due") {
            Row(horizontalArrangement = Arrangement.spacedBy(space.sm.dp), verticalAlignment = Alignment.CenterVertically) {
                val due = row.due
                val dueColor = if (due != null) due.status.role().color() else scheme.onSurfaceVariant
                Pill(due != null, { pickingDue = true }) {
                    MemoIcon(if (due != null) Tokens.Icon.Item.due else Tokens.Icon.Action.setDue, null, dueColor, 16.dp)
                    Text(
                        due?.label ?: "Set a due date",
                        color = dueColor,
                        style = MaterialTheme.typography.labelLarge,
                        fontWeight = if (due != null) FontWeight.SemiBold else null,
                    )
                }
                if (due != null) {
                    Pill(false, { model.send(Request.SetDue(workspace, row.id, null)) }) {
                        MemoIcon(Tokens.Icon.Ui.close, "Clear due date", size = 16.dp)
                    }
                }
            }
        }

        if (!row.done && row.due != null && detail.snoozeOptions.isNotEmpty()) {
            Section(row.snoozedUntil?.let { "Snoozed until ${it.label}" } ?: "Snooze") {
                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(space.sm.dp),
                    verticalArrangement = Arrangement.spacedBy(space.sm.dp),
                ) {
                    detail.snoozeOptions.forEach { option ->
                        Pill(false, { model.send(Request.Snooze(workspace, row.id, option.until)) }) {
                            MemoIcon(Tokens.Icon.Action.snooze, null, size = 16.dp)
                            PillText(option.label, false)
                        }
                    }
                }
            }
        }

        if (Action.SET_SHOW_FROM in row.actions) {
            val showFrom = row.showFrom
            Section(showFrom?.let { current -> current.from?.let { "Shown from ${it.label}" } ?: "Show ${current.label}" } ?: "Show from") {
                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(space.sm.dp),
                    verticalArrangement = Arrangement.spacedBy(space.sm.dp),
                ) {
                    detail.showFromOptions.forEach { option ->
                        val selected = option.value == showFrom?.value
                        Pill(selected, { model.send(Request.SetShowFrom(workspace, row.id, option.value)) }) {
                            PillText(option.label, selected)
                        }
                    }
                    val custom = showFrom?.takeIf { current -> detail.showFromOptions.none { it.value == current.value } }
                    Pill(custom != null, { pickingShowFrom = true }) {
                        MemoIcon(Tokens.Icon.Action.setDue, null, size = 16.dp)
                        PillText(custom?.label ?: "Pick a date…", custom != null)
                    }
                    if (showFrom != null) {
                        Pill(false, { model.send(Request.SetShowFrom(workspace, row.id, null)) }) {
                            MemoIcon(Tokens.Icon.Ui.close, "Clear show from", size = 16.dp)
                        }
                    }
                }
            }
        }

        Row(verticalAlignment = Alignment.CenterVertically) {
            val stamps = listOfNotNull(detail.created?.let { "Created ${it.label}" }, detail.updated?.let { "updated ${it.label}" })
            Text(
                stamps.joinToString(" · "),
                style = MaterialTheme.typography.bodySmall,
                color = Tokens.Color.Text.secondary.color(),
                modifier = Modifier.weight(1f),
            )
            if (row.done) {
                FilledTonalButton(onClick = { model.send(Request.Reopen(workspace, row.id)) }) {
                    MemoIcon(Tokens.Icon.Action.reopen, null, scheme.onSecondaryContainer, 18.dp)
                    Text("Reopen", Modifier.padding(start = space.sm.dp))
                }
            } else {
                Button(onClick = { model.send(Request.Complete(workspace, row.id)) { model.todo = null } }) {
                    MemoIcon(Tokens.Icon.Action.complete, null, scheme.onPrimary, 18.dp)
                    Text("Done", Modifier.padding(start = space.sm.dp))
                }
            }
        }
    }

    if (pickingDue) {
        DayPicker(row.due?.value, "Next", { pickingDue = false }) { pickedDay = it }
    }
    if (pickingShowFrom) {
        DayPicker(row.showFrom?.from?.value, "Set", { pickingShowFrom = false }) { day ->
            model.send(Request.SetShowFrom(workspace, row.id, day))
        }
    }
    pickedDay?.let { day ->
        val current = row.due?.value?.takeIf { it.length > 10 }?.let { LocalTime.parse(it.substring(11, 16)) } ?: LocalTime.of(9, 0)
        val state = rememberTimePickerState(initialHour = current.hour, initialMinute = current.minute, is24Hour = true)
        AlertDialog(
            onDismissRequest = { pickedDay = null },
            title = { Text("Time") },
            text = { TimePicker(state) },
            confirmButton = {
                TextButton(onClick = {
                    pickedDay = null
                    model.send(Request.SetDue(workspace, row.id, "%sT%02d:%02d".format(day, state.hour, state.minute)))
                }) { Text("Set") }
            },
            dismissButton = {
                TextButton(onClick = {
                    pickedDay = null
                    model.send(Request.SetDue(workspace, row.id, day))
                }) { Text("All day") }
            },
        )
    }
    if (deleting) {
        ConfirmDialog("Delete todo?", row.text, "Delete", { deleting = false }) {
            deleting = false
            model.send(Request.Delete(workspace, Kind.TODO, row.id)) { model.todo = null }
        }
    }
    if (moving) {
        MoveDialog(model, workspace, { moving = false }) { to ->
            moving = false
            model.send(Request.MoveToWorkspace(workspace, Kind.TODO, row.id, to)) { model.todo = null }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun DayPicker(value: String?, confirm: String, onDismiss: () -> Unit, onPick: (String) -> Unit) {
    val initial = (value?.take(10)?.let(LocalDate::parse) ?: LocalDate.now()).atStartOfDay(ZoneOffset.UTC).toInstant().toEpochMilli()
    val state = rememberDatePickerState(initialSelectedDateMillis = initial)
    DatePickerDialog(
        onDismissRequest = onDismiss,
        confirmButton = {
            TextButton(onClick = {
                onDismiss()
                state.selectedDateMillis?.let { millis ->
                    onPick(Instant.ofEpochMilli(millis).atZone(ZoneOffset.UTC).toLocalDate().toString())
                }
            }) { Text(confirm) }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel") } },
    ) { DatePicker(state) }
}

@Composable
fun Section(title: String, content: @Composable () -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(Tokens.Size.Space.sm.dp)) {
        Text(title, style = MaterialTheme.typography.labelLarge, color = Tokens.Color.Text.secondary.color())
        content()
    }
}
