package nl.luukblankenstijn.memo

import android.app.Application
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import memo.core.Changes
import memo.core.Request
import memo.core.Response
import memo.core.TodoList
import memo.core.WorkspaceSummary
import memo.ffi.Memo
import memo.ffi.MemoException
import memo.ffi.WatchHandle
import memo.ffi.WatchListener

data class UiState(
    val workspaces: List<WorkspaceSummary> = emptyList(),
    val current: String? = null,
    val todos: TodoList? = null,
    val error: String? = null,
)

class MemoViewModel(application: Application) : AndroidViewModel(application) {
    private val memo: Memo = Memo.open(File(application.filesDir, "memo").also { it.mkdirs() }.path)
    private val state = MutableStateFlow(UiState())
    val ui: StateFlow<UiState> = state.asStateFlow()
    private val watch: WatchHandle = memo.watch(object : WatchListener {
        override fun onChanges(changes: Changes) = reload()
        override fun onError(error: MemoException) {}
    })

    init {
        reload()
    }

    private suspend fun call(request: Request): Response? = withContext(Dispatchers.IO) {
        try {
            memo.handle(request)
        } catch (error: MemoException.Failed) {
            state.update { it.copy(error = error.reason) }
            null
        }
    }

    fun reload() {
        viewModelScope.launch {
            val workspaces = (call(Request.Workspaces) as? Response.Workspaces)?.v1?.workspaces ?: return@launch
            val current = state.value.current?.takeIf { name -> workspaces.any { it.name == name } }
                ?: workspaces.firstOrNull()?.name
            val todos = current?.let { (call(Request.Todos(workspace = it)) as? Response.Todos)?.v1 }
            state.update { it.copy(workspaces = workspaces, current = current, todos = todos) }
        }
    }

    fun select(workspace: String) {
        state.update { it.copy(current = workspace, todos = null) }
        reload()
    }

    fun act(request: Request) {
        viewModelScope.launch {
            call(request)
            reload()
        }
    }

    fun dismissError() = state.update { it.copy(error = null) }

    override fun onCleared() {
        watch.stop()
        memo.close()
    }
}
