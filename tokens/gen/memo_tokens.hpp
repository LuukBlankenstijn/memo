#pragma once

#include <string_view>

namespace memo::tokens {

enum class ColorRole {
    primary,
    on_primary,
    primary_container,
    on_primary_container,
    secondary,
    on_secondary,
    secondary_container,
    on_secondary_container,
    tertiary,
    on_tertiary,
    tertiary_container,
    on_tertiary_container,
    error,
    on_error,
    error_container,
    on_error_container,
    surface,
    on_surface,
    surface_container,
    on_surface_variant,
    outline_variant,
};

namespace color::status {
inline constexpr ColorRole overdue = ColorRole::error;
inline constexpr ColorRole today = ColorRole::primary;
inline constexpr ColorRole tomorrow = ColorRole::tertiary;
inline constexpr ColorRole upcoming = ColorRole::on_surface_variant;
inline constexpr ColorRole later = ColorRole::on_surface_variant;
}

namespace color::priority {
inline constexpr ColorRole high = ColorRole::error;
inline constexpr ColorRole medium = ColorRole::tertiary;
inline constexpr ColorRole low = ColorRole::primary;
}

namespace color::text {
inline constexpr ColorRole primary = ColorRole::on_surface;
inline constexpr ColorRole secondary = ColorRole::on_surface_variant;
inline constexpr ColorRole done = ColorRole::outline_variant;
inline constexpr ColorRole highlight = ColorRole::primary;
inline constexpr ColorRole issue = ColorRole::error;
inline constexpr ColorRole conflict = ColorRole::error;
}

namespace color::badge {
inline constexpr ColorRole background = ColorRole::error;
inline constexpr ColorRole foreground = ColorRole::on_error;
}

namespace icon::kind {
inline constexpr std::string_view todo = "square";
inline constexpr std::string_view note = "notes";
}

namespace icon::item {
inline constexpr std::string_view workspace = "folder";
inline constexpr std::string_view done = "square-check";
inline constexpr std::string_view due = "calendar-due";
inline constexpr std::string_view snoozed = "alarm-snooze";
inline constexpr std::string_view priority = "flag";
inline constexpr std::string_view details = "align-left";
inline constexpr std::string_view checklist = "list-check";
inline constexpr std::string_view conflict = "git-merge";
inline constexpr std::string_view issue = "alert-triangle";
inline constexpr std::string_view search = "search";
inline constexpr std::string_view add = "plus";
inline constexpr std::string_view muted = "bell-off";
}

namespace icon::action {
inline constexpr std::string_view complete = "check";
inline constexpr std::string_view reopen = "arrow-back-up";
inline constexpr std::string_view edit = "pencil";
inline constexpr std::string_view delete_ = "trash";
inline constexpr std::string_view set_due = "calendar";
inline constexpr std::string_view set_priority = "flag";
inline constexpr std::string_view snooze = "alarm-snooze";
inline constexpr std::string_view move = "arrows-move-vertical";
inline constexpr std::string_view move_workspace = "folder-share";
inline constexpr std::string_view resolve_conflict = "git-merge";
}

namespace icon::sort {
inline constexpr std::string_view priority = "flag";
inline constexpr std::string_view due = "calendar-due";
inline constexpr std::string_view manual = "arrows-sort";
}

namespace icon::ui {
inline constexpr std::string_view back = "arrow-left";
inline constexpr std::string_view close = "x";
inline constexpr std::string_view more = "dots-vertical";
inline constexpr std::string_view expand = "chevron-down";
inline constexpr std::string_view collapse = "chevron-up";
inline constexpr std::string_view send = "arrow-up";
inline constexpr std::string_view new_workspace = "folder-plus";
inline constexpr std::string_view settings = "settings";
inline constexpr std::string_view overdue = "alarm";
inline constexpr std::string_view grip = "menu-2";
inline constexpr std::string_view mute = "bell-off";
inline constexpr std::string_view unmute = "bell";
inline constexpr std::string_view active_hours = "clock";
}

namespace size::space {
inline constexpr int xs = 4;
inline constexpr int sm = 8;
inline constexpr int md = 12;
inline constexpr int lg = 16;
inline constexpr int xl = 24;
}

namespace size::radius {
inline constexpr int sm = 4;
inline constexpr int md = 8;
inline constexpr int lg = 12;
}

namespace size::font {
inline constexpr int caption = 12;
inline constexpr int body = 14;
inline constexpr int title = 16;
inline constexpr int heading = 20;
}

namespace size::icon {
inline constexpr int sm = 14;
inline constexpr int md = 18;
inline constexpr int lg = 24;
}

}
