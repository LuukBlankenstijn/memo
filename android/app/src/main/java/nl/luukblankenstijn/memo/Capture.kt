package nl.luukblankenstijn.memo

import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.service.quicksettings.TileService
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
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
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import memo.core.Priority
import memo.core.Request
import memo.core.Response
import memo.ffi.MemoException
import memo.tokens.Tokens

class CaptureActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        val shared = intent.getStringExtra(Intent.EXTRA_TEXT).orEmpty()
        val subject = intent.getStringExtra(Intent.EXTRA_SUBJECT).orEmpty()
        val workspace = intent.getStringExtra(EXTRA_WORKSPACE)
        val preferences = getSharedPreferences("memo", MODE_PRIVATE)
        setContent {
            MemoTheme(savedPalette(), savedAppearance().isDark()) {
                Capture(
                    initialText = listOf(subject, shared).filter { it.isNotBlank() }.joinToString("\n"),
                    initialWorkspace = workspace ?: preferences.getString("workspace", null),
                    onDone = ::finish,
                )
            }
        }
    }

    companion object {
        const val EXTRA_WORKSPACE = "workspace"

        fun intent(context: Context, workspace: String? = null) = Intent(context, CaptureActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK)
            .apply { workspace?.let { putExtra(EXTRA_WORKSPACE, it) } }
    }
}

@Composable
fun Capture(initialText: String, initialWorkspace: String?, onDone: () -> Unit) {
    val context = LocalContext.current
    val memo = context.memo
    val workspaces = remember { (memo.handle(Request.Workspaces) as Response.Workspaces).v1.workspaces.map { it.name } }
    var workspace by remember { mutableStateOf(initialWorkspace?.takeIf { it in workspaces } ?: workspaces.firstOrNull()) }
    var text by remember { mutableStateOf(initialText) }
    val multiline = initialText.contains('\n') || initialText.length > 120
    var note by remember { mutableStateOf(multiline) }
    var priority by remember { mutableStateOf(Priority.MEDIUM) }
    var error by remember { mutableStateOf<String?>(null) }
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { focus.requestFocus() }
    val scheme = MaterialTheme.colorScheme
    val space = Tokens.Size.Space

    fun save() {
        val target = workspace ?: return
        val value = text.trim()
        if (value.isEmpty()) return
        try {
            memo.handle(
                if (note) Request.AddNote(target, value, null)
                else Request.AddTodo(target, value.lineSequence().first(), value.lines().drop(1).joinToString("\n").trim(), null, priority),
            )
            onDone()
        } catch (failure: MemoException.Failed) {
            error = failure.reason
        }
    }

    Box(
        Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.4f)).clickable(onClick = onDone),
        contentAlignment = Alignment.BottomCenter,
    ) {
        Surface(
            Modifier.fillMaxWidth().imePadding().clickable(enabled = false) {},
            shape = RoundedCornerShape(topStart = 28.dp, topEnd = 28.dp),
            color = scheme.surfaceContainerLow,
        ) {
            Column(
                Modifier.navigationBarsPadding().padding(space.xl.dp),
                verticalArrangement = Arrangement.spacedBy(space.md.dp),
            ) {
                if (workspaces.isEmpty()) {
                    Text("Create a workspace in memo first.", color = Tokens.Color.Text.secondary.color())
                    return@Column
                }
                Row(horizontalArrangement = Arrangement.spacedBy(space.sm.dp)) {
                    Pill(!note, { note = false }) { PillText("Todo", !note) }
                    Pill(note, { note = true }) { PillText("Note", note) }
                }
                LazyRow(horizontalArrangement = Arrangement.spacedBy(space.sm.dp)) {
                    items(workspaces) { name ->
                        Pill(name == workspace, { workspace = name }) { PillText(name, name == workspace) }
                    }
                }
                Box(
                    Modifier.fillMaxWidth().heightIn(min = 56.dp)
                        .background(scheme.surfaceContainer, RoundedCornerShape(16.dp)).padding(space.md.dp),
                ) {
                    if (text.isEmpty()) {
                        Text(if (note) "Write a note…" else "Add a todo…", color = scheme.onSurfaceVariant, style = MaterialTheme.typography.bodyLarge)
                    }
                    BasicTextField(
                        value = text,
                        onValueChange = { text = it },
                        textStyle = MaterialTheme.typography.bodyLarge.copy(color = scheme.onSurface),
                        cursorBrush = SolidColor(scheme.primary),
                        keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences),
                        modifier = Modifier.fillMaxWidth().focusRequester(focus),
                    )
                }
                error?.let { Text(it, color = scheme.error) }
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(space.sm.dp)) {
                    if (!note) {
                        listOf(Priority.LOW, Priority.MEDIUM, Priority.HIGH).forEach { choice ->
                            Pill(priority == choice, { priority = choice }) {
                                PriorityChip(choice.role().color(), 12.dp)
                                PillText(choice.label(), priority == choice)
                            }
                        }
                    }
                    Box(Modifier.weight(1f))
                    Button(onClick = ::save, enabled = text.isNotBlank() && workspace != null) { Text("Add") }
                }
            }
        }
    }
}

class CaptureTile : TileService() {
    override fun onClick() {
        val intent = CaptureActivity.intent(this)
        if (Build.VERSION.SDK_INT >= 34) {
            startActivityAndCollapse(PendingIntent.getActivity(this, 0, intent, PendingIntent.FLAG_IMMUTABLE))
        } else {
            @Suppress("DEPRECATION")
            startActivityAndCollapse(intent)
        }
    }
}
