package nl.luukblankenstijn.memo

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import memo.core.Kind
import memo.core.Request
import memo.core.Response
import memo.core.Version
import memo.tokens.Tokens

@Composable
fun ConflictsScreen(model: MemoViewModel, workspace: String) {
    val conflicts = rememberResponse<Response.Conflicts>(model, Request.Conflicts(workspace))?.v1?.conflicts
    Scaffold(containerColor = MaterialTheme.colorScheme.surface) { padding ->
        Column(Modifier.padding(padding).fillMaxSize().padding(horizontal = Tokens.Size.Space.md.dp)) {
            Header("Conflicts in $workspace", model::back)
            when {
                conflicts == null -> Unit
                conflicts.isEmpty() -> Panel(Modifier.fillMaxWidth()) { Empty("No conflicts left.") }
                else -> LazyColumn(
                    contentPadding = PaddingValues(bottom = Tokens.Size.Space.xl.dp),
                    verticalArrangement = Arrangement.spacedBy(Tokens.Size.Space.lg.dp),
                ) {
                    item(key = "hint") {
                        Text(
                            "Pick the version to keep; the others are deleted.",
                            color = Tokens.Color.Text.secondary.color(),
                            modifier = Modifier.padding(horizontal = Tokens.Size.Space.xs.dp),
                        )
                    }
                    items(conflicts, key = { it.id }) { conflict ->
                        Panel(Modifier.fillMaxWidth()) {
                            Column(
                                Modifier.padding(Tokens.Size.Space.md.dp),
                                verticalArrangement = Arrangement.spacedBy(Tokens.Size.Space.md.dp),
                            ) {
                                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Tokens.Size.Space.sm.dp)) {
                                    MemoIcon(if (conflict.kind == Kind.TODO) Tokens.Icon.Kind.todo else Tokens.Icon.Kind.note, null, size = 16.dp)
                                    Text(
                                        "${if (conflict.kind == Kind.TODO) "Todo" else "Note"} · ${conflict.copies.size + 1} versions",
                                        style = MaterialTheme.typography.labelLarge,
                                        color = Tokens.Color.Text.secondary.color(),
                                    )
                                }
                                conflict.current?.let { version ->
                                    VersionCard("This device", version) {
                                        model.send(Request.ResolveConflict(workspace, conflict.kind, conflict.id, "current"))
                                    }
                                }
                                conflict.copies.forEach { copy ->
                                    val from = listOfNotNull(copy.device.takeIf { it.isNotBlank() }, copy.conflictedAt?.label)
                                    VersionCard(from.joinToString(" · ").ifEmpty { "Other version" }, copy.version) {
                                        model.send(Request.ResolveConflict(workspace, conflict.kind, conflict.id, copy.file))
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
fun VersionCard(heading: String, version: Version, onKeep: () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    Surface(Modifier.fillMaxWidth(), shape = panelShape, color = scheme.surfaceContainerHigh) {
        Column(Modifier.padding(Tokens.Size.Space.md.dp), verticalArrangement = Arrangement.spacedBy(Tokens.Size.Space.sm.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Tokens.Size.Space.sm.dp)) {
                version.priority?.let { PriorityChip(it.role().color(), 12.dp) }
                Text(
                    version.title,
                    style = MaterialTheme.typography.bodyLarge,
                    fontWeight = FontWeight.Medium,
                    textDecoration = if (version.done == true) TextDecoration.LineThrough else null,
                    modifier = Modifier.weight(1f),
                )
                version.due?.let { StatusPill(it.label, it.status.role().color()) }
            }
            if (version.body.isNotBlank() && version.body.trim() != version.title) {
                Text(version.body, maxLines = 6, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodyMedium, color = Tokens.Color.Text.secondary.color())
            }
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    listOfNotNull(heading, version.updated?.let { "updated ${it.label}" }).joinToString(" · "),
                    style = MaterialTheme.typography.bodySmall,
                    color = Tokens.Color.Text.secondary.color(),
                    modifier = Modifier.weight(1f),
                )
                FilledTonalButton(onClick = onKeep) { Text("Keep") }
            }
        }
    }
}
