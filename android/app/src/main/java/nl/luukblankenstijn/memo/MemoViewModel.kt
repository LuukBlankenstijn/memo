package nl.luukblankenstijn.memo

import android.app.Application
import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.edit
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import memo.core.Changes
import memo.core.Request
import memo.core.Response
import memo.ffi.Memo
import memo.ffi.MemoException
import memo.ffi.WatchHandle
import memo.ffi.WatchListener

sealed interface Screen {
    data object Home : Screen
    data class Note(val workspace: String, val id: String?, val draft: String = "") : Screen
    data class Conflicts(val workspace: String) : Screen
}

enum class Tab { TODOS, NOTES }

data class OpenTodo(val workspace: String, val id: String)

class MemoViewModel(application: Application) : AndroidViewModel(application) {
    private val memo: Memo = Memo.open(File(application.filesDir, "memo").also { it.mkdirs() }.path)
    private val preferences = application.getSharedPreferences("memo", Context.MODE_PRIVATE)
    private val changes = MutableStateFlow(0)
    val version: StateFlow<Int> = changes.asStateFlow()

    val stack = mutableStateListOf<Screen>(Screen.Home)
    var workspace by mutableStateOf(preferences.getString("workspace", null))
        private set
    var tab by mutableStateOf(Tab.TODOS)
    var query by mutableStateOf("")
    var showDone by mutableStateOf(false)
    var todo by mutableStateOf<OpenTodo?>(null)
    var error by mutableStateOf<String?>(null)
    var palette by mutableStateOf(
        Palette.entries.firstOrNull { it.name == preferences.getString("palette", null) } ?: Palette.WALLPAPER,
    )
        private set
    var appearance by mutableStateOf(
        Appearance.entries.firstOrNull { it.name == preferences.getString("appearance", null) } ?: Appearance.SYSTEM,
    )
        private set

    private val watch: WatchHandle = memo.watch(object : WatchListener {
        override fun onChanges(changes: Changes) = changed()
        override fun onError(error: MemoException) {}
    })

    private fun changed() = changes.update { it + 1 }

    fun selectWorkspace(name: String?) {
        workspace = name
        preferences.edit { putString("workspace", name) }
    }

    fun selectPalette(choice: Palette) {
        palette = choice
        preferences.edit { putString("palette", choice.name) }
    }

    fun selectAppearance(choice: Appearance) {
        appearance = choice
        preferences.edit { putString("appearance", choice.name) }
    }

    suspend fun query(request: Request): Response? = withContext(Dispatchers.IO) {
        try {
            memo.handle(request)
        } catch (failure: MemoException.Failed) {
            null
        }
    }

    fun send(request: Request, after: Long = 0, then: (Response) -> Unit = {}) {
        viewModelScope.launch {
            delay(after)
            val response = withContext(Dispatchers.IO) {
                try {
                    memo.handle(request)
                } catch (failure: MemoException.Failed) {
                    error = failure.reason
                    null
                }
            }
            response?.let(then)
            changed()
        }
    }

    fun open(screen: Screen) {
        stack.add(screen)
    }

    fun back() {
        if (stack.size > 1) stack.removeAt(stack.lastIndex)
    }

    override fun onCleared() {
        watch.stop()
        memo.close()
    }
}
