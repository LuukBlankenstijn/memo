import java.nio.file.Files
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import memo.core.ErrorCode
import memo.core.Changes
import memo.core.Priority
import memo.core.Request
import memo.core.Response
import memo.ffi.Memo
import memo.ffi.MemoException
import memo.ffi.WatchListener

fun check(condition: Boolean, message: String) {
    if (!condition) throw AssertionError(message)
}

class Recorder : WatchListener {
    val latch = CountDownLatch(1)
    var changes: Changes? = null

    override fun onChanges(changes: Changes) {
        this.changes = changes
        latch.countDown()
    }

    override fun onError(error: MemoException) {}
}

fun main() {
    val dir = Files.createTempDirectory("memo-kotlin")
    val memo = Memo.open(dir.toString())

    val recorder = Recorder()
    val watch = memo.watch(recorder)

    memo.handle(Request.CreateWorkspace(name = "work"))
    val added = memo.handle(
        Request.AddTodo(workspace = "work", text = "Pay rent", details = "", due = "2026-12-24", priority = Priority.HIGH),
    )
    check(added is Response.Todo, "add_todo answers with a TodoDetail: $added")
    val todo = (added as Response.Todo).v1
    check(todo.row.text == "Pay rent" && todo.row.priority == Priority.HIGH, "the todo round-trips: $todo")

    val list = memo.handle(Request.Todos(workspace = "work")) as Response.Todos
    check(list.v1.open.map { it.text } == listOf("Pay rent"), "the list holds the todo: ${list.v1}")
    check(list.v1.counts.open == 1u, "counts are unsigned: ${list.v1.counts}")

    try {
        memo.handle(Request.Todos(workspace = "nope"))
        throw AssertionError("a missing workspace must fail")
    } catch (error: MemoException.Failed) {
        check(error.code == ErrorCode.NOT_FOUND, "errors carry the protocol code: ${error.code}")
    }

    val json = memo.handleJson("""{"op":"workspaces"}""")
    check(json.contains("\"name\":\"work\""), "the JSON protocol answers too: $json")

    check(recorder.latch.await(10, TimeUnit.SECONDS), "the watch reports changes")
    check(recorder.changes!!.changed.contains("work") || recorder.changes!!.workspaces, "changes name the workspace")
    watch.stop()
    memo.close()
    println("kotlin bindings ok")
}
