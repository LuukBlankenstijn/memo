package nl.luukblankenstijn.memo

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Checkbox
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FloatingActionButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.PrimaryScrollableTabRow
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Tab
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import memo.core.Request
import memo.core.TodoRow
import memo.tokens.Tokens

class MainActivity : ComponentActivity() {
    private val model: MemoViewModel by viewModels()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        setContent {
            MemoTheme {
                MemoScreen(model)
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun MemoScreen(model: MemoViewModel) {
    val ui by model.ui.collectAsStateWithLifecycle()
    var adding by remember { mutableStateOf(false) }

    Scaffold(
        topBar = { TopAppBar(title = { Text("memo") }) },
        floatingActionButton = {
            FloatingActionButton(onClick = { adding = true }) { Text("+", fontSize = 24.sp) }
        },
    ) { padding ->
        Column(Modifier.padding(padding).fillMaxSize()) {
            if (ui.workspaces.isNotEmpty()) {
                val selected = ui.workspaces.indexOfFirst { it.name == ui.current }.coerceAtLeast(0)
                PrimaryScrollableTabRow(selectedTabIndex = selected, edgePadding = 16.dp) {
                    ui.workspaces.forEach { workspace ->
                        Tab(
                            selected = workspace.name == ui.current,
                            onClick = { model.select(workspace.name) },
                            text = { Text(workspace.name) },
                        )
                    }
                }
            }
            val todos = ui.todos
            when {
                ui.workspaces.isEmpty() -> Empty("No workspaces yet. Tap + to create one.")
                todos == null -> Empty("Loading…")
                todos.open.isEmpty() && todos.done.isEmpty() -> Empty("Nothing to do.")
                else -> LazyColumn(Modifier.fillMaxSize()) {
                    items(todos.open + todos.done, key = { it.id }) { row ->
                        TodoItem(row) { done ->
                            val workspace = ui.current ?: return@TodoItem
                            model.act(
                                if (done) Request.Complete(workspace = workspace, id = row.id)
                                else Request.Reopen(workspace = workspace, id = row.id),
                            )
                        }
                    }
                }
            }
        }
    }

    if (adding) {
        AddDialog(
            title = if (ui.current == null) "New workspace" else "New todo",
            onDismiss = { adding = false },
            onConfirm = { text ->
                adding = false
                val workspace = ui.current
                model.act(
                    if (workspace == null) Request.CreateWorkspace(name = text)
                    else Request.AddTodo(workspace = workspace, text = text, details = "", due = null, priority = memo.core.Priority.MEDIUM),
                )
            },
        )
    }

    ui.error?.let { error ->
        AlertDialog(
            onDismissRequest = model::dismissError,
            confirmButton = { TextButton(onClick = model::dismissError) { Text("OK") } },
            text = { Text(error) },
        )
    }
}

@Composable
fun Empty(text: String) {
    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        Text(text, color = Tokens.Color.Text.secondary.color())
    }
}

@Composable
fun TodoItem(row: TodoRow, onDone: (Boolean) -> Unit) {
    val priority = Tokens.Color.Priority
    val chip = when (row.priority) {
        memo.core.Priority.HIGH -> priority.high
        memo.core.Priority.MEDIUM -> priority.medium
        memo.core.Priority.LOW -> priority.low
    }
    Row(
        Modifier.fillMaxWidth().padding(horizontal = Tokens.Size.Space.lg.dp, vertical = Tokens.Size.Space.xs.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Tokens.Size.Space.sm.dp),
    ) {
        Box(
            Modifier.size(16.dp).background(chip.color(), RoundedCornerShape(Tokens.Size.Radius.sm.dp)),
        )
        Checkbox(checked = row.done, onCheckedChange = onDone)
        Text(
            row.text,
            modifier = Modifier.weight(1f),
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
            textDecoration = if (row.done) TextDecoration.LineThrough else null,
            color = if (row.done) Tokens.Color.Text.done.color() else MaterialTheme.colorScheme.onSurface,
        )
        row.due?.let { due ->
            val status = Tokens.Color.Status
            val role = when (due.status) {
                memo.core.DueStatus.OVERDUE -> status.overdue
                memo.core.DueStatus.TODAY -> status.today
                memo.core.DueStatus.TOMORROW -> status.tomorrow
                memo.core.DueStatus.UPCOMING -> status.upcoming
                memo.core.DueStatus.LATER -> status.later
                null -> Tokens.Color.Text.done
            }
            Text(due.label, fontSize = Tokens.Size.Font.caption.sp, color = role.color())
        }
        Spacer(Modifier.size(0.dp))
    }
}

@Composable
fun AddDialog(title: String, onDismiss: () -> Unit, onConfirm: (String) -> Unit) {
    var text by remember { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(title) },
        text = { OutlinedTextField(value = text, onValueChange = { text = it }, singleLine = true) },
        confirmButton = {
            TextButton(onClick = { onConfirm(text.trim()) }, enabled = text.isNotBlank()) { Text("Add") }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel") } },
    )
}
