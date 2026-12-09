package nl.luukblankenstijn.memo

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable

class MainActivity : ComponentActivity() {
    private val model: MemoViewModel by viewModels()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        setContent {
            MemoTheme(model.palette) {
                MemoApp(model)
            }
        }
    }
}

@Composable
fun MemoApp(model: MemoViewModel) {
    BackHandler(enabled = model.stack.size > 1) { model.back() }
    BackHandler(enabled = model.stack.size == 1 && model.query.isNotEmpty()) { model.query = "" }
    when (val screen = model.stack.last()) {
        Screen.Home -> HomeScreen(model)
        is Screen.Note -> NoteScreen(model, screen)
        is Screen.Conflicts -> ConflictsScreen(model, screen.workspace)
    }
    model.error?.let { error ->
        AlertDialog(
            onDismissRequest = { model.error = null },
            confirmButton = { TextButton(onClick = { model.error = null }) { Text("OK") } },
            text = { Text(error) },
        )
    }
}
