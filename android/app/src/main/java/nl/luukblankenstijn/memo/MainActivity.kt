package nl.luukblankenstijn.memo

import android.graphics.Color
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect

class MainActivity : ComponentActivity() {
    private val model: MemoViewModel by viewModels()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        setContent {
            val dark = model.appearance.isDark()
            LaunchedEffect(dark) {
                val style = if (dark) SystemBarStyle.dark(Color.TRANSPARENT)
                else SystemBarStyle.light(Color.TRANSPARENT, Color.TRANSPARENT)
                enableEdgeToEdge(style, style)
            }
            MemoTheme(model.palette, dark) {
                MemoApp(model)
            }
        }
    }
}

@Composable
fun MemoApp(model: MemoViewModel) {
    BackHandler(enabled = model.stack.size > 1) { model.back() }
    BackHandler(enabled = model.stack.size == 1 && model.query.isNotEmpty()) { model.query = "" }
    AnimatedContent(
        targetState = model.stack.size to model.stack.last(),
        transitionSpec = {
            val forward = targetState.first >= initialState.first
            (slideInHorizontally { width -> if (forward) width / 5 else -width / 5 } + fadeIn())
                .togetherWith(slideOutHorizontally { width -> if (forward) -width / 5 else width / 5 } + fadeOut())
        },
        label = "screen",
    ) { (_, screen) ->
        when (screen) {
            Screen.Home -> HomeScreen(model)
            is Screen.Note -> NoteScreen(model, screen)
            is Screen.Conflicts -> ConflictsScreen(model, screen.workspace)
        }
    }
    model.error?.let { error ->
        AlertDialog(
            onDismissRequest = { model.error = null },
            confirmButton = { TextButton(onClick = { model.error = null }) { Text("OK") } },
            text = { Text(error) },
        )
    }
}
