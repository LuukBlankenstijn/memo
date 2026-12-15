package memo.tokens

enum class ColorRole {
    Primary,
    OnPrimary,
    PrimaryContainer,
    OnPrimaryContainer,
    Secondary,
    OnSecondary,
    SecondaryContainer,
    OnSecondaryContainer,
    Tertiary,
    OnTertiary,
    TertiaryContainer,
    OnTertiaryContainer,
    Error,
    OnError,
    ErrorContainer,
    OnErrorContainer,
    Surface,
    OnSurface,
    SurfaceContainer,
    OnSurfaceVariant,
    OutlineVariant,
}

object Tokens {
    object Color {
        object Status {
            val overdue = ColorRole.Error
            val today = ColorRole.Primary
            val tomorrow = ColorRole.Tertiary
            val upcoming = ColorRole.OnSurfaceVariant
            val later = ColorRole.OnSurfaceVariant
        }
        object Priority {
            val high = ColorRole.Error
            val medium = ColorRole.Tertiary
            val low = ColorRole.Primary
        }
        object Text {
            val primary = ColorRole.OnSurface
            val secondary = ColorRole.OnSurfaceVariant
            val done = ColorRole.OutlineVariant
            val highlight = ColorRole.Primary
            val issue = ColorRole.Error
            val conflict = ColorRole.Error
        }
        object Badge {
            val background = ColorRole.Error
            val foreground = ColorRole.OnError
        }
    }
    object Icon {
        object Kind {
            const val todo = "square"
            const val note = "notes"
        }
        object Item {
            const val workspace = "folder"
            const val done = "square-check"
            const val due = "calendar-due"
            const val snoozed = "alarm-snooze"
            const val priority = "flag"
            const val details = "align-left"
            const val checklist = "list-check"
            const val conflict = "git-merge"
            const val issue = "alert-triangle"
            const val search = "search"
            const val add = "plus"
            const val muted = "bell-off"
        }
        object Action {
            const val complete = "check"
            const val reopen = "arrow-back-up"
            const val edit = "pencil"
            const val delete = "trash"
            const val setDue = "calendar"
            const val setPriority = "flag"
            const val snooze = "alarm-snooze"
            const val move = "arrows-move-vertical"
            const val moveWorkspace = "folder-share"
            const val resolveConflict = "git-merge"
        }
        object Sort {
            const val priority = "flag"
            const val due = "calendar-due"
            const val manual = "arrows-sort"
        }
        object Ui {
            const val back = "arrow-left"
            const val close = "x"
            const val more = "dots-vertical"
            const val expand = "chevron-down"
            const val collapse = "chevron-up"
            const val send = "arrow-up"
            const val newWorkspace = "folder-plus"
            const val settings = "settings"
            const val overdue = "alarm"
            const val grip = "menu-2"
            const val mute = "bell-off"
            const val unmute = "bell"
            const val activeHours = "clock"
        }
    }
    object Size {
        object Space {
            const val xs = 4
            const val sm = 8
            const val md = 12
            const val lg = 16
            const val xl = 24
        }
        object Radius {
            const val sm = 4
            const val md = 8
            const val lg = 12
        }
        object Font {
            const val caption = 12
            const val body = 14
            const val title = 16
            const val heading = 20
        }
        object Icon {
            const val sm = 14
            const val md = 18
            const val lg = 24
        }
    }
}
