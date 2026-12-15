package nl.luukblankenstijn.memo

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Button
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import sh.calvin.reorderable.ReorderableItem
import sh.calvin.reorderable.rememberReorderableLazyListState
import memo.core.DueStatus
import memo.core.Kind
import memo.core.NoteRow
import memo.core.Priority
import memo.core.Request
import memo.core.Response
import memo.core.Sort
import memo.core.TodoRow
import memo.core.WorkspaceSummary
import memo.tokens.Tokens

fun Priority.role() = when (this) {
    Priority.HIGH -> Tokens.Color.Priority.high
    Priority.MEDIUM -> Tokens.Color.Priority.medium
    Priority.LOW -> Tokens.Color.Priority.low
}

fun Priority.label() = when (this) {
    Priority.HIGH -> "High"
    Priority.MEDIUM -> "Medium"
    Priority.LOW -> "Low"
}

fun DueStatus?.role() = when (this) {
    DueStatus.OVERDUE -> Tokens.Color.Status.overdue
    DueStatus.TODAY -> Tokens.Color.Status.today
    DueStatus.TOMORROW -> Tokens.Color.Status.tomorrow
    DueStatus.UPCOMING -> Tokens.Color.Status.upcoming
    DueStatus.LATER -> Tokens.Color.Status.later
    null -> Tokens.Color.Text.done
}

private val sortLabels = listOf(
    Triple(Sort.PRIORITY, "Priority", Tokens.Icon.Sort.priority),
    Triple(Sort.DUE, "Due date", Tokens.Icon.Sort.due),
    Triple(Sort.MANUAL, "Manual", Tokens.Icon.Sort.manual),
)

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun HomeScreen(model: MemoViewModel) {
    val list = rememberResponse<Response.Workspaces>(model, Request.Workspaces)?.v1
    val workspaces = list?.workspaces
    val current = workspaces?.firstOrNull { it.name == model.workspace } ?: workspaces?.firstOrNull()
    RefreshAt(model, list?.nextChange)
    LaunchedEffect(current?.name) {
        if (workspaces != null && current?.name != model.workspace) model.selectWorkspace(current?.name)
    }
    var creating by remember { mutableStateOf(false) }
    var settings by remember { mutableStateOf(false) }
    val searching = model.query.isNotBlank()

    Scaffold(
        containerColor = MaterialTheme.colorScheme.surface,
        bottomBar = { if (current != null && !searching) QuickAdd(model, current.name) },
    ) { padding ->
        Column(
            Modifier.padding(padding).fillMaxSize().padding(horizontal = Tokens.Size.Space.md.dp),
            verticalArrangement = Arrangement.spacedBy(Tokens.Size.Space.md.dp),
        ) {
            Header("memo", null) {
                if (current != null && model.tab == Tab.TODOS && !searching) SortMenu(model, current)
                MemoIconButton(Tokens.Icon.Ui.settings, "Settings") { settings = true }
            }
            if (workspaces != null && current != null) {
                WorkspacePills(model, workspaces, current) { creating = true }
                Toolbar(model)
            }
            if (workspaces == null) return@Column
            AnimatedContent(
                targetState = Triple(current?.name, model.tab, searching),
                transitionSpec = {
                    (fadeIn(tween(220)) + slideInVertically { it / 24 }).togetherWith(fadeOut(tween(120)))
                },
                modifier = Modifier.fillMaxWidth().weight(1f, fill = false),
                label = "list",
            ) { (name, tab, search) ->
                val fill = Modifier.fillMaxWidth()
                val shown = workspaces.firstOrNull { it.name == name }
                when {
                    shown == null -> Panel(fill) {
                        Empty("No workspaces yet.") {
                            Button(onClick = { creating = true }) { Text("Create a workspace") }
                        }
                    }
                    search -> SearchResults(model, fill)
                    tab == Tab.TODOS -> TodoPanel(model, shown, fill)
                    else -> NotePanel(model, shown.name, fill)
                }
            }
        }
    }

    model.todo?.let { open -> TodoSheet(model, open) }
    if (creating) {
        TextDialog(title = "New workspace", confirm = "Create", onDismiss = { creating = false }) { name ->
            creating = false
            model.send(Request.CreateWorkspace(name)) { model.selectWorkspace(name) }
        }
    }
    if (settings) {
        ModalBottomSheet(onDismissRequest = { settings = false }) {
            Column(
                Modifier.verticalScroll(rememberScrollState()).imePadding()
                    .padding(horizontal = Tokens.Size.Space.xl.dp).padding(bottom = Tokens.Size.Space.xl.dp),
                verticalArrangement = Arrangement.spacedBy(Tokens.Size.Space.md.dp),
            ) {
                Text("Appearance", style = MaterialTheme.typography.titleMedium)
                Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Size.Space.sm.dp)) {
                    Appearance.entries.forEach { appearance ->
                        val selected = model.appearance == appearance
                        Pill(selected, { model.selectAppearance(appearance) }) { PillText(appearance.label, selected) }
                    }
                }
                Text("Colours", style = MaterialTheme.typography.titleMedium, modifier = Modifier.padding(top = Tokens.Size.Space.sm.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Size.Space.sm.dp)) {
                    Palette.entries.forEach { palette ->
                        val selected = model.palette == palette
                        Pill(selected, { model.selectPalette(palette) }) { PillText(palette.label, selected) }
                    }
                }
                Box(Modifier.padding(top = Tokens.Size.Space.sm.dp)) { ReminderSettingsSection(model) }
                Box(Modifier.padding(top = Tokens.Size.Space.sm.dp)) { HomeScreenSettingsSection(model) }
                Box(Modifier.padding(top = Tokens.Size.Space.sm.dp)) { SyncSettingsSection() }
                Box(Modifier.padding(top = Tokens.Size.Space.sm.dp)) { UpdateSettingsSection() }
            }
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
fun WorkspacePills(model: MemoViewModel, workspaces: List<WorkspaceSummary>, current: WorkspaceSummary, onCreate: () -> Unit) {
    var renaming by remember { mutableStateOf<WorkspaceSummary?>(null) }
    var deleting by remember { mutableStateOf<WorkspaceSummary?>(null) }
    var muting by remember { mutableStateOf<String?>(null) }
    LazyRow(horizontalArrangement = Arrangement.spacedBy(Tokens.Size.Space.sm.dp)) {
        items(workspaces, key = { it.name }) { workspace ->
            val selected = workspace.name == current.name
            var menu by remember { mutableStateOf(false) }
            Box {
                Pill(
                    selected = selected,
                    onClick = {
                        model.selectWorkspace(workspace.name)
                        model.query = ""
                    },
                    modifier = if (workspace.mute.muted) Modifier.alpha(0.38f) else Modifier,
                    onLongClick = { menu = true },
                ) {
                    if (workspace.conflicts > 0u) MemoIcon(Tokens.Icon.Item.conflict, "Conflicts", Tokens.Color.Text.conflict.color(), 16.dp)
                    if (workspace.mute.muted) MemoIcon(Tokens.Icon.Item.muted, workspace.mute.label, size = 16.dp)
                    PillText(workspace.name, selected)
                    val badge = workspace.overdue + workspace.dueToday
                    if (badge > 0u) Badge(badge.toString(), workspace.overdue > 0u)
                }
                DropdownMenu(expanded = menu, onDismissRequest = { menu = false }, shape = RoundedCornerShape(16.dp)) {
                    workspace.mute.label?.let { label ->
                        DropdownMenuItem(
                            text = { Text(label, color = Tokens.Color.Text.secondary.color()) },
                            leadingIcon = { MemoIcon(Tokens.Icon.Item.muted, null) },
                            enabled = false,
                            onClick = {},
                        )
                    }
                    DropdownMenuItem(
                        text = { Text("Rename") },
                        leadingIcon = { MemoIcon(Tokens.Icon.Action.edit, null) },
                        onClick = {
                            menu = false
                            renaming = workspace
                        },
                    )
                    if (workspace.mute.muted) {
                        DropdownMenuItem(
                            text = { Text("Unmute") },
                            leadingIcon = { MemoIcon(Tokens.Icon.Ui.unmute, null) },
                            onClick = {
                                menu = false
                                model.send(Request.Unmute(workspace.name))
                            },
                        )
                    }
                    DropdownMenuItem(
                        text = { Text(if (workspace.mute.muted) "Mute options…" else "Mute…") },
                        leadingIcon = { MemoIcon(Tokens.Icon.Ui.mute, null) },
                        onClick = {
                            menu = false
                            muting = workspace.name
                        },
                    )
                    if (workspace.conflicts > 0u) {
                        DropdownMenuItem(
                            text = { Text("Resolve conflicts") },
                            leadingIcon = { MemoIcon(Tokens.Icon.Action.resolveConflict, null) },
                            onClick = {
                                menu = false
                                model.open(Screen.Conflicts(workspace.name))
                            },
                        )
                    }
                    DropdownMenuItem(
                        text = { Text("Delete", color = MaterialTheme.colorScheme.error) },
                        leadingIcon = { MemoIcon(Tokens.Icon.Action.delete, null, MaterialTheme.colorScheme.error) },
                        onClick = {
                            menu = false
                            deleting = workspace
                        },
                    )
                }
            }
        }
        item(key = "new") {
            Pill(selected = false, onClick = onCreate) {
                MemoIcon(Tokens.Icon.Ui.newWorkspace, "New workspace", size = 18.dp)
            }
        }
    }

    muting?.let { name -> MuteSheet(model, name) { muting = null } }
    renaming?.let { workspace ->
        TextDialog(title = "Rename workspace", confirm = "Rename", initial = workspace.name, onDismiss = { renaming = null }) { name ->
            renaming = null
            model.send(Request.RenameWorkspace(workspace.name, name)) {
                if (model.workspace == workspace.name) model.selectWorkspace(name)
            }
        }
    }
    deleting?.let { workspace ->
        val empty = workspace.open == 0u && workspace.notes == 0u
        ConfirmDialog(
            title = "Delete ${workspace.name}?",
            text = if (empty) "This workspace has no open todos or notes."
            else "This deletes ${plural(workspace.open, "open todo")} and ${plural(workspace.notes, "note")}, and its done todos.",
            confirm = "Delete",
            onDismiss = { deleting = null },
        ) {
            deleting = null
            model.send(Request.DeleteWorkspace(workspace.name, force = !empty))
        }
    }
}

fun plural(count: UInt, word: String) = "$count $word${if (count == 1u) "" else "s"}"

@Composable
fun Badge(text: String, urgent: Boolean) {
    val scheme = MaterialTheme.colorScheme
    Text(
        text,
        color = if (urgent) scheme.onError else scheme.onPrimary,
        fontSize = 11.sp,
        fontWeight = FontWeight.Bold,
        modifier = Modifier.clip(CircleShape).background(if (urgent) scheme.error else scheme.primary)
            .padding(horizontal = 6.dp, vertical = 1.dp),
    )
}

@Composable
fun Toolbar(model: MemoViewModel) {
    val scheme = MaterialTheme.colorScheme
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Tokens.Size.Space.sm.dp)) {
        Row(
            Modifier.height(40.dp).clip(RoundedCornerShape(20.dp)).background(scheme.surfaceContainer).padding(3.dp),
        ) {
            listOf(Tab.TODOS to Tokens.Icon.Kind.todo, Tab.NOTES to Tokens.Icon.Kind.note).forEach { (tab, iconName) ->
                val selected = model.tab == tab && model.query.isBlank()
                Row(
                    Modifier.height(34.dp).clip(RoundedCornerShape(17.dp))
                        .background(if (selected) scheme.secondaryContainer else scheme.surfaceContainer)
                        .clickable {
                            model.tab = tab
                            model.query = ""
                        }
                        .padding(horizontal = 12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    MemoIcon(iconName, null, if (selected) scheme.onSecondaryContainer else scheme.onSurfaceVariant, 16.dp)
                    PillText(if (tab == Tab.TODOS) "Todos" else "Notes", selected)
                }
            }
        }
        Row(
            Modifier.weight(1f).height(40.dp).clip(RoundedCornerShape(20.dp)).background(scheme.surfaceContainer)
                .padding(start = 12.dp, end = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Tokens.Size.Space.sm.dp),
        ) {
            MemoIcon(Tokens.Icon.Item.search, null, size = 16.dp)
            Box(Modifier.weight(1f)) {
                if (model.query.isEmpty()) {
                    Text("Search", color = scheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
                }
                BasicTextField(
                    value = model.query,
                    onValueChange = { model.query = it },
                    singleLine = true,
                    textStyle = MaterialTheme.typography.bodyMedium.copy(color = scheme.onSurface),
                    cursorBrush = SolidColor(scheme.primary),
                    modifier = Modifier.fillMaxWidth(),
                )
            }
            if (model.query.isNotEmpty()) {
                Box(Modifier.size(32.dp).clip(CircleShape).clickable { model.query = "" }, contentAlignment = Alignment.Center) {
                    MemoIcon(Tokens.Icon.Ui.close, "Clear search", size = 16.dp)
                }
            }
        }
    }
}

@Composable
fun SortMenu(model: MemoViewModel, workspace: WorkspaceSummary) {
    var open by remember { mutableStateOf(false) }
    Box {
        val currentIcon = sortLabels.first { it.first == workspace.sort }.third
        MemoIconButton(currentIcon, "Sort") { open = true }
        DropdownMenu(expanded = open, onDismissRequest = { open = false }, shape = RoundedCornerShape(16.dp)) {
            sortLabels.forEach { (sort, label, iconName) ->
                val selected = workspace.sort == sort
                DropdownMenuItem(
                    text = { Text(label, fontWeight = if (selected) FontWeight.SemiBold else null) },
                    leadingIcon = {
                        MemoIcon(iconName, null, if (selected) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant)
                    },
                    trailingIcon = { if (selected) MemoIcon(Tokens.Icon.Action.complete, null, MaterialTheme.colorScheme.primary) },
                    onClick = {
                        open = false
                        model.send(Request.SetSort(workspace.name, sort))
                    },
                )
            }
        }
    }
}

@Composable
fun TodoPanel(model: MemoViewModel, workspace: WorkspaceSummary, modifier: Modifier) {
    val todos = rememberResponse<Response.Todos>(model, Request.Todos(workspace.name))?.v1 ?: return
    Panel(modifier) {
        todos.mute.label?.let { MutedIndicator(it) }
        if (todos.open.isEmpty() && todos.later.isEmpty() && todos.done.isEmpty()) return@Panel Empty("Nothing to do.")
        val manual = todos.sort == Sort.MANUAL
        var open by remember(todos.open) { mutableStateOf(todos.open) }
        val listState = rememberLazyListState()
        val haptics = LocalHapticFeedback.current
        val reorder = rememberReorderableLazyListState(listState) { from, to ->
            val fromIndex = open.indexOfFirst { it.id == from.key }
            val toIndex = open.indexOfFirst { it.id == to.key }
            if (fromIndex >= 0 && toIndex >= 0) {
                open = open.toMutableList().apply { add(toIndex, removeAt(fromIndex)) }
                haptics.performHapticFeedback(HapticFeedbackType.SegmentFrequentTick)
            }
        }
        LazyColumn(state = listState, contentPadding = PaddingValues(vertical = 6.dp)) {
            if (open.isEmpty()) {
                item(key = "all-done") {
                    Box(Modifier.animateItem()) { Empty(if (todos.later.isEmpty()) "All todos are done." else "Nothing to do right now.") }
                }
            }
            itemsIndexed(open, key = { _, row -> row.id }) { index, row ->
                ReorderableItem(reorder, key = row.id, enabled = manual) { dragging ->
                    Column(if (dragging) Modifier.background(MaterialTheme.colorScheme.surfaceContainerHigh) else Modifier) {
                        if (index > 0 && !dragging) Divider()
                        val handle = if (manual) {
                            Modifier.draggableHandle(
                                onDragStarted = { haptics.performHapticFeedback(HapticFeedbackType.GestureThresholdActivate) },
                                onDragStopped = {
                                    val position = open.indexOfFirst { it.id == row.id }
                                    if (position >= 0 && todos.open.getOrNull(position)?.id != row.id) {
                                        model.send(Request.MoveTodo(workspace.name, row.id, position.toUInt()))
                                    }
                                },
                            )
                        } else {
                            null
                        }
                        TodoRowView(model, workspace.name, row, handle)
                    }
                }
            }
            if (todos.later.isNotEmpty()) {
                item(key = "later-header") {
                    Box(Modifier.animateItem()) {
                        val next = todos.later.first().showFrom?.from?.label?.let { " · next $it" }.orEmpty()
                        CollapsibleHeader("${todos.later.size} later$next", "later", model.showLater) { model.showLater = !model.showLater }
                    }
                }
                if (model.showLater) {
                    itemsIndexed(todos.later, key = { _, row -> row.id }) { index, row ->
                        Column(Modifier.animateItem()) {
                            if (index > 0) Divider()
                            TodoRowView(model, workspace.name, row, null, row.showFrom?.from?.label)
                        }
                    }
                }
            }
            if (todos.done.isNotEmpty()) {
                item(key = "done-header") {
                    Box(Modifier.animateItem()) {
                        CollapsibleHeader("Done · ${todos.done.size}", "done", model.showDone) { model.showDone = !model.showDone }
                    }
                }
                if (model.showDone) {
                    itemsIndexed(todos.done, key = { _, row -> row.id }) { index, row ->
                        Column(Modifier.animateItem()) {
                            if (index > 0) Divider()
                            TodoRowView(model, workspace.name, row, null)
                        }
                    }
                }
            }
        }
    }
}

@Composable
fun CollapsibleHeader(title: String, name: String, expanded: Boolean, onToggle: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().clickable(onClick = onToggle).padding(horizontal = 16.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Tokens.Size.Space.sm.dp),
    ) {
        Text(title, style = MaterialTheme.typography.labelLarge, color = Tokens.Color.Text.secondary.color(), modifier = Modifier.weight(1f))
        val rotation by animateFloatAsState(if (expanded) 180f else 0f, label = "chevron")
        Box(Modifier.graphicsLayer { rotationZ = rotation }) {
            MemoIcon(Tokens.Icon.Ui.expand, if (expanded) "Hide $name" else "Show $name", size = 18.dp)
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
fun TodoRowView(model: MemoViewModel, workspace: String, row: TodoRow, dragHandle: Modifier?, shownFrom: String? = null) {
    var menu by remember { mutableStateOf(false) }
    val priority = row.priority.role().color()
    var shownDone by remember(row.id) { mutableStateOf(row.done) }
    LaunchedEffect(row.done) { shownDone = row.done }
    val haptics = LocalHapticFeedback.current
    fun toggle() {
        val done = !shownDone
        shownDone = done
        if (done) haptics.performHapticFeedback(HapticFeedbackType.Confirm)
        model.send(if (done) Request.Complete(workspace, row.id) else Request.Reopen(workspace, row.id), after = 450)
    }
    Box {
        Row(
            Modifier.fillMaxWidth().heightIn(min = 52.dp)
                .combinedClickable(onClick = { model.todo = OpenTodo(workspace, row.id) }, onLongClick = { menu = true })
                .padding(start = if (dragHandle != null) 0.dp else 4.dp, end = 14.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            dragHandle?.let { handle ->
                Box(handle.size(36.dp, 48.dp), contentAlignment = Alignment.Center) {
                    MemoIcon(Tokens.Icon.Ui.grip, "Drag to reorder", Tokens.Color.Text.secondary.color(), 18.dp)
                }
            }
            IconButton(onClick = ::toggle) {
                AnimatedCheck(
                    shownDone,
                    if (shownDone) Tokens.Color.Text.done.color() else priority,
                    22.dp,
                    if (shownDone) "Mark as to do" else "Mark as done",
                )
            }
            StrikeText(
                row.text,
                struck = shownDone,
                color = if (shownDone) Tokens.Color.Text.done.color() else Tokens.Color.Text.primary.color(),
                style = MaterialTheme.typography.bodyLarge,
                maxLines = 2,
                modifier = Modifier.weight(1f).padding(vertical = 10.dp),
            )
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                if (row.hasDetails) MemoIcon(Tokens.Icon.Item.details, "Has details", Tokens.Color.Text.secondary.color(), 16.dp)
                if (row.conflict) MemoIcon(Tokens.Icon.Item.conflict, "Conflict", Tokens.Color.Text.conflict.color(), 16.dp)
                shownFrom?.let { StatusPill("from $it", Tokens.Color.Text.secondary.color()) }
                val snoozed = row.snoozedUntil
                if (!row.done && snoozed != null) {
                    StatusPill(snoozed.label, Tokens.Color.Text.secondary.color())
                } else {
                    row.due?.let { due -> StatusPill(due.label, if (row.done) Tokens.Color.Text.done.color() else due.status.role().color()) }
                }
            }
        }
        DropdownMenu(expanded = menu, onDismissRequest = { menu = false }, shape = RoundedCornerShape(16.dp)) {
            DropdownMenuItem(
                text = { Text(if (row.done) "Mark as to do" else "Mark as done") },
                leadingIcon = { MemoIcon(if (row.done) Tokens.Icon.Action.reopen else Tokens.Icon.Action.complete, null) },
                onClick = {
                    menu = false
                    toggle()
                },
            )
            Priority.entries.filter { it != row.priority }.forEach { priority ->
                DropdownMenuItem(
                    text = { Text("${priority.label()} priority") },
                    leadingIcon = { PriorityChip(priority.role().color(), 12.dp) },
                    onClick = {
                        menu = false
                        model.send(Request.SetPriority(workspace, row.id, priority))
                    },
                )
            }
            DropdownMenuItem(
                text = { Text("Delete", color = MaterialTheme.colorScheme.error) },
                leadingIcon = { MemoIcon(Tokens.Icon.Action.delete, null, MaterialTheme.colorScheme.error) },
                onClick = {
                    menu = false
                    model.send(Request.Delete(workspace, Kind.TODO, row.id))
                },
            )
        }
    }
}

@Composable
fun NotePanel(model: MemoViewModel, workspace: String, modifier: Modifier) {
    val notes = rememberResponse<Response.Notes>(model, Request.Notes(workspace))?.v1?.notes ?: return
    Panel(modifier) {
        if (notes.isEmpty()) return@Panel Empty("No notes yet.")
        LazyColumn(contentPadding = PaddingValues(vertical = 6.dp)) {
            itemsIndexed(notes, key = { _, row -> row.id }) { index, row ->
                if (index > 0) Divider()
                NoteRowView(model, workspace, row)
            }
        }
    }
}

@Composable
fun NoteRowView(model: MemoViewModel, workspace: String, row: NoteRow) {
    Row(
        Modifier.fillMaxWidth().clickable { model.open(Screen.Note(workspace, row.id)) }
            .padding(horizontal = 16.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Tokens.Size.Space.md.dp),
    ) {
        MemoIcon(Tokens.Icon.Kind.note, null, size = 20.dp)
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(row.title, style = MaterialTheme.typography.bodyLarge, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (row.excerpt.isNotBlank()) {
                Text(row.excerpt, style = MaterialTheme.typography.bodyMedium, maxLines = 1, overflow = TextOverflow.Ellipsis, color = Tokens.Color.Text.secondary.color())
            }
        }
        Column(horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                if (row.conflict) MemoIcon(Tokens.Icon.Item.conflict, "Conflict", Tokens.Color.Text.conflict.color(), 16.dp)
                if (row.issues.isNotEmpty()) MemoIcon(Tokens.Icon.Item.issue, "Issue", Tokens.Color.Text.issue.color(), 16.dp)
                row.checklist?.let { StatusPill("${it.done}/${it.total}", if (it.done == it.total) Tokens.Color.Text.done.color() else Tokens.Color.Text.highlight.color()) }
            }
            row.updated?.let { Text(it.label, fontSize = Tokens.Size.Font.caption.sp, color = Tokens.Color.Text.secondary.color()) }
        }
    }
}

@Composable
fun SearchResults(model: MemoViewModel, modifier: Modifier) {
    var settled by remember { mutableStateOf("") }
    LaunchedEffect(model.query) {
        delay(150)
        settled = model.query.trim()
    }
    val results = rememberResponse<Response.Search>(
        model,
        settled.takeIf { it.isNotEmpty() }?.let { Request.Search(it, null, null) },
    )?.v1?.results ?: return
    Panel(modifier) {
        if (results.isEmpty()) return@Panel Empty("No results.")
        LazyColumn(contentPadding = PaddingValues(vertical = 6.dp)) {
            itemsIndexed(results, key = { _, hit -> "${hit.workspace}/${hit.id}" }) { index, hit ->
                if (index > 0) Divider()
                Row(
                    Modifier.fillMaxWidth().clickable {
                        if (hit.kind == Kind.TODO) model.todo = OpenTodo(hit.workspace, hit.id)
                        else model.open(Screen.Note(hit.workspace, hit.id))
                    }.padding(horizontal = 16.dp, vertical = 12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(Tokens.Size.Space.md.dp),
                ) {
                    MemoIcon(
                        when {
                            hit.kind == Kind.NOTE -> Tokens.Icon.Kind.note
                            hit.done -> Tokens.Icon.Item.done
                            else -> Tokens.Icon.Kind.todo
                        },
                        null,
                        size = 20.dp,
                    )
                    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                        Text(
                            highlighted(hit.title),
                            style = MaterialTheme.typography.bodyLarge,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            textDecoration = if (hit.done) TextDecoration.LineThrough else null,
                        )
                        hit.snippet?.let {
                            Text(highlighted(it), style = MaterialTheme.typography.bodyMedium, maxLines = 2, overflow = TextOverflow.Ellipsis, color = Tokens.Color.Text.secondary.color())
                        }
                    }
                    StatusPill(hit.workspace, Tokens.Color.Text.secondary.color())
                }
            }
        }
    }
}

@Composable
fun QuickAdd(model: MemoViewModel, workspace: String) {
    val scheme = MaterialTheme.colorScheme
    var text by remember(workspace, model.tab) { mutableStateOf("") }
    var priority by remember(workspace) { mutableStateOf(Priority.MEDIUM) }
    val todos = model.tab == Tab.TODOS
    fun submit() {
        val value = text.trim()
        if (value.isEmpty()) return
        if (todos) {
            model.send(Request.AddTodo(workspace, value, "", null, priority))
        } else {
            model.open(Screen.Note(workspace, null, "# $value\n\n"))
        }
        text = ""
    }
    Surface(color = scheme.surface) {
        Row(
            Modifier.fillMaxWidth().windowInsetsPadding(WindowInsets.navigationBars.union(WindowInsets.ime))
                .padding(horizontal = Tokens.Size.Space.md.dp, vertical = Tokens.Size.Space.sm.dp)
                .height(52.dp).clip(RoundedCornerShape(26.dp)).background(scheme.surfaceContainerHigh)
                .padding(start = 4.dp, end = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (todos) {
                Box(
                    Modifier.size(44.dp).clip(CircleShape).clickable {
                        priority = Priority.entries[(Priority.entries.indexOf(priority) + Priority.entries.size - 1) % Priority.entries.size]
                    },
                    contentAlignment = Alignment.Center,
                ) { PriorityChip(priority.role().color(), 14.dp) }
            } else {
                Box(Modifier.size(44.dp), contentAlignment = Alignment.Center) { MemoIcon(Tokens.Icon.Kind.note, null, size = 18.dp) }
            }
            Box(Modifier.weight(1f)) {
                if (text.isEmpty()) {
                    Text(
                        if (todos) "Add a todo…" else "Start a note…",
                        color = scheme.onSurfaceVariant,
                        style = MaterialTheme.typography.bodyLarge,
                    )
                }
                BasicTextField(
                    value = text,
                    onValueChange = { text = it },
                    singleLine = true,
                    textStyle = MaterialTheme.typography.bodyLarge.copy(color = scheme.onSurface),
                    cursorBrush = SolidColor(scheme.primary),
                    keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences, imeAction = ImeAction.Done),
                    keyboardActions = KeyboardActions(onDone = { submit() }),
                    modifier = Modifier.fillMaxWidth(),
                )
            }
            Spacer(Modifier.size(Tokens.Size.Space.sm.dp))
            val ready = text.isNotBlank()
            val sendBackground by animateColorAsState(if (ready) scheme.primary else scheme.surfaceContainerHighest, label = "send")
            val sendScale by animateFloatAsState(if (ready) 1f else 0.85f, spring(dampingRatio = 0.5f), label = "send-scale")
            Box(
                Modifier.size(40.dp).graphicsLayer { scaleX = sendScale; scaleY = sendScale }.clip(CircleShape)
                    .background(sendBackground)
                    .clickable(enabled = ready, onClick = ::submit),
                contentAlignment = Alignment.Center,
            ) {
                MemoIcon(Tokens.Icon.Ui.send, if (todos) "Add todo" else "Write note", if (ready) scheme.onPrimary else scheme.onSurfaceVariant, 20.dp)
            }
        }
    }
}
