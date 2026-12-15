--!nonstrict
local cli = require("./lib/cli.luau")
local tokens = require("./lib/tokens.luau")
local calendar = require("./lib/calendar.luau")
local blocks = require("./lib/blocks.luau")
local uistate = require("./lib/uistate.luau")

local PANEL_WIDTH = 700
local PANEL_PADDING = 14
local SCROLLBAR_GUTTER = 14
local ROW_GAP = tokens.size.space.sm
local GRIP_W = 24
local GLYPH_BTN_W = 32
local DUE_LABEL_W = 96
local CONTENT_W = PANEL_WIDTH - 2 * PANEL_PADDING - SCROLLBAR_GUTTER
local DRAG_TYPE = "memo-todo"
local COMPLETE_SOUND = "memo-complete"
local MENU_HEADER_CHARS = 42
local REFRESH_TICKS = 60
local CELL_W, CELL_H = 44, 36
local TIME_SELECT_W = 84
local MUTED_OPACITY = 0.55

local PRIORITY_LABEL = { high = "High", medium = "Medium", low = "Low" }
local NEXT_SORT = { priority = "due", due = "manual", manual = "priority" }
local SORT_LABEL = { priority = "Priority", due = "Due date", manual = "Manual" }
local DAYS = { "mon", "tue", "wed", "thu", "fri", "sat", "sun" }
local DEFAULT_ACTIVE_DAYS = { "mon", "tue", "wed", "thu", "fri" }
local DURATION_UNITS = { "minutes", "hours", "days", "weeks" }
local DURATION_SUFFIX = { "m", "h", "d", "w" }
local HOUR_OPTIONS, MINUTE_OPTIONS = {}, {}
for h = 0, 23 do
    HOUR_OPTIONS[h + 1] = string.format("%02d", h)
end
for m = 0, 59 do
    MINUTE_OPTIONS[m + 1] = string.format("%02d", m)
end

local pluginVersion = (function()
    local text = noctalia.readFile("plugin.toml")
    if type(text) ~= "string" then
        return ""
    end
    return ("\n" .. text):match('\nversion%s*=%s*"([^"]+)"') or ""
end)()

local saved = uistate.load()
local current = saved.workspace
local view = saved.view
local hideDone = saved.hideDone
local showCount = saved.showCount
local showLater = false

local workspaces = {}
local todoList = nil
local noteList = nil
local screen = nil
local editingId = nil
local draftText = ""
local strip = nil
local stripText = ""
local errorText = nil
local query = ""
local searchResults = nil
local searchSeq = 0
local searchFocusRev = 0
local panelOpen = false
local ticks = 0
local soundReady = false

local render
local formulas = {}
local formulasWanted = {}
local typesetting = false

local function formulaColor()
    return noctalia.getColor("on_surface") or "#000000"
end

local function formula(latex)
    local entry = formulas[formulaColor() .. latex]
    if entry == nil then
        formulasWanted[latex] = true
    end
    return entry or nil
end

local function typesetFormulas()
    if typesetting or next(formulasWanted) == nil then
        return
    end
    local scale = 1
    for _, output in ipairs(noctalia.outputs()) do
        if output.focused then
            scale = output.scaleFactor or output.scale or 1
        end
    end
    local color = formulaColor()
    local latex = {}
    for source in formulasWanted do
        table.insert(latex, source)
    end
    formulasWanted = {}
    typesetting = true
    cli.formulas(latex, blocks.FORMULA_SIZE, scale, color, function(reply)
        typesetting = false
        for index, source in ipairs(latex) do
            formulas[color .. source] = reply[index] or false
        end
        render()
    end)
end

local function persist()
    uistate.save({ workspace = current, view = view, hideDone = hideDone, showCount = showCount })
    noctalia.state.set("memo_show_count", showCount)
end

local function isBlank(text)
    return noctalia.string.trim(text or "") == ""
end

local function plural(count, word)
    return count .. " " .. word .. (count == 1 and "" or "s")
end

local function strike(text)
    if text == "" or utf8.len(text) == nil then
        return text
    end
    local out = {}
    for _, code in utf8.codes(text) do
        table.insert(out, utf8.char(code))
        table.insert(out, "\u{0336}")
    end
    return table.concat(out)
end

local function shorten(text)
    local length = utf8.len(text)
    if length == nil or length <= MENU_HEADER_CHARS then
        return text
    end
    return text:sub(1, (utf8.offset(text, MENU_HEADER_CHARS + 1) or 0) - 1) .. "…"
end

local function hasAction(item, action)
    for _, candidate in ipairs(item.actions or {}) do
        if candidate == action then
            return true
        end
    end
    return false
end

local function findWorkspace(name)
    for _, workspace in ipairs(workspaces) do
        if workspace.name == name then
            return workspace
        end
    end
    return nil
end

local function findTodo(id)
    if todoList == nil then
        return nil
    end
    for _, group in ipairs({ todoList.open, todoList.later, todoList.done }) do
        for _, row in ipairs(group) do
            if row.id == id then
                return row
            end
        end
    end
    return nil
end

local function findNote(id)
    for _, row in ipairs(noteList ~= nil and noteList.notes or {}) do
        if row.id == id then
            return row
        end
    end
    return nil
end

local function fail(reply)
    errorText = reply.error.message
    render()
end

local function loadView()
    local workspace = current
    if workspace == nil then
        todoList, noteList = nil, nil
        render()
        return
    end
    local op = view == "notes" and "notes" or "todos"
    cli.request({ op = op, workspace = workspace }, function(reply)
        if workspace ~= current then
            return
        end
        if reply.error ~= nil then
            fail(reply)
            return
        end
        if op == "notes" then
            noteList = reply
        else
            todoList = reply
        end
        render()
    end)
end

local function loadScreen()
    if screen == nil or screen.editing then
        return
    end
    if screen.kind == "note" then
        cli.request({ op = "note", workspace = screen.workspace, id = screen.id }, function(reply)
            if screen == nil or screen.kind ~= "note" or screen.editing then
                return
            end
            if reply.error ~= nil then
                screen = nil
                fail(reply)
                return
            end
            screen.note = reply
            render()
        end)
    elseif screen.kind == "todo" then
        cli.request({ op = "todo", workspace = screen.workspace, id = screen.id }, function(reply)
            if screen == nil or screen.kind ~= "todo" then
                return
            end
            if reply.error ~= nil then
                screen = nil
                fail(reply)
                return
            end
            screen.detail = reply
            if not screen.editingDetails then
                screen.details = reply.details
            end
            render()
        end)
    elseif screen.kind == "conflicts" then
        cli.request({ op = "conflicts", workspace = screen.workspace }, function(reply)
            if screen == nil or screen.kind ~= "conflicts" then
                return
            end
            if reply.error ~= nil then
                fail(reply)
                return
            end
            screen.conflict = nil
            for _, conflict in ipairs(reply.conflicts) do
                if conflict.kind == screen.itemKind and conflict.id == screen.id then
                    screen.conflict = conflict
                end
            end
            if screen.conflict == nil then
                screen = nil
            end
            render()
        end)
    end
end

local function runSearch()
    searchSeq += 1
    local seq = searchSeq
    if isBlank(query) then
        searchResults = nil
        render()
        return
    end
    cli.request({ op = "search", query = query }, function(reply)
        if seq ~= searchSeq then
            return
        end
        if reply.error ~= nil then
            fail(reply)
            return
        end
        searchResults = reply.results
        render()
    end)
end

local function reload()
    cli.request({ op = "workspaces" }, function(reply)
        if reply.error ~= nil then
            fail(reply)
            return
        end
        workspaces = reply.workspaces
        if current == nil or findWorkspace(current) == nil then
            current = workspaces[1] ~= nil and workspaces[1].name or nil
            todoList, noteList = nil, nil
            persist()
        end
        loadView()
        loadScreen()
        if searchResults ~= nil then
            runSearch()
        end
    end)
end

local function act(request, nullKeys, after)
    errorText = nil
    cli.request(request, function(reply)
        if reply.error ~= nil then
            fail(reply)
            return
        end
        if after ~= nil then
            after(reply)
        end
        reload()
    end, nullKeys)
end

local function actAll(requests)
    if #requests == 0 then
        return
    end
    errorText = nil
    cli.sequence(requests, function(reply)
        if reply.error ~= nil then
            errorText = reply.error.message
        end
        reload()
    end)
end

local function chimeComplete()
    if soundReady and noctalia.getConfig("sound_on_complete") then
        noctalia.sound.play(COMPLETE_SOUND)
    end
end

local function selectWorkspace(name)
    if name == current then
        return
    end
    current = name
    todoList, noteList = nil, nil
    editingId = nil
    screen = nil
    persist()
    render()
    loadView()
end

local function setView(name)
    view = name
    editingId = nil
    persist()
    render()
    loadView()
end

local function setPriority(row, priority)
    act({ op = "set_priority", workspace = current, id = row.id, priority = priority })
end

local function setDone(row, done)
    if done then
        act({ op = "complete", workspace = current, id = row.id }, nil, chimeComplete)
    else
        act({ op = "reopen", workspace = current, id = row.id })
    end
end

local function deleteItem(kind, id)
    if editingId == id then
        editingId = nil
    end
    act({ op = "delete", workspace = current, kind = kind, id = id })
end

local function enterEdit(row)
    editingId = row.id
    draftText = row.text
    render()
end

local function addTodo()
    if current == nil then
        return
    end
    if view == "notes" then
        screen = { kind = "note", workspace = current, id = nil, editing = true, draft = "" }
        render()
        return
    end
    editingId = "new"
    draftText = ""
    render()
end

local function commitEdit()
    local id, text = editingId, noctalia.string.trim(draftText)
    editingId = nil
    if id == "new" then
        if text ~= "" then
            act({ op = "add_todo", workspace = current, text = text })
            return
        end
    elseif id ~= nil and text ~= "" then
        local row = findTodo(id)
        if row ~= nil and row.text ~= text then
            act({ op = "edit_todo", workspace = current, id = id, text = text })
            return
        end
    end
    render()
end

local function moveToWorkspace(kind, id, target)
    act({ op = "move_to_workspace", workspace = current, kind = kind, id = id, to = target })
end

local function openPicker(row)
    local draft = row.due ~= nil and calendar.parse(row.due.value) or calendar.inMinutes(15)
    screen = { kind = "picker", workspace = current, id = row.id, row = row, draft = draft, snooze = {}, error = nil, back = screen }
    render()
    cli.request({ op = "todo", workspace = current, id = row.id }, function(reply)
        if screen ~= nil and screen.kind == "picker" and screen.id == row.id and reply.error == nil then
            screen.snooze = reply.snooze_options
            render()
        end
    end)
end

local function openShowFromPicker(row)
    local from = row.show_from ~= nil and row.show_from.from or nil
    local draft = calendar.parse(from ~= nil and from.value or os.date("%Y-%m-%d"))
    screen = { kind = "picker", showFrom = true, workspace = current, id = row.id, row = row, draft = draft, snooze = {}, error = nil, back = screen }
    render()
end

local function openMutePicker(name)
    screen = { kind = "picker", mute = true, workspace = name, draft = calendar.inMinutes(60), amount = "", unit = 1, snooze = {}, error = nil, back = screen }
    render()
end

local function openActiveHours(name)
    local schedule = findWorkspace(name).mute.schedule
    local days = {}
    for _, day in ipairs(schedule ~= nil and schedule.days or DEFAULT_ACTIVE_DAYS) do
        days[day] = true
    end
    local h1, m1, h2, m2 = 8, 0, 18, 0
    if schedule ~= nil and schedule.hours ~= nil then
        h1, m1, h2, m2 = schedule.hours:match("^(%d+):(%d+)-(%d+):(%d+)$")
    end
    screen = {
        kind = "hours",
        workspace = name,
        schedule = schedule,
        days = days,
        allDay = schedule ~= nil and schedule.hours == nil,
        start = { hour = tonumber(h1), minute = tonumber(m1) },
        finish = { hour = tonumber(h2), minute = tonumber(m2) },
        error = nil,
        back = screen,
    }
    render()
end

local function openTodo(workspace, id)
    cli.request({ op = "todo", workspace = workspace, id = id }, function(reply)
        if reply.error ~= nil then
            fail(reply)
            return
        end
        screen = {
            kind = "todo",
            workspace = workspace,
            id = id,
            rev = 0,
            detail = reply,
            text = reply.text,
            details = reply.details,
        }
        render()
    end)
end

local function openNote(workspace, id)
    screen = { kind = "note", workspace = workspace, id = id, editing = false, note = nil }
    render()
    loadScreen()
end

local function openConflicts(kind, id)
    screen = { kind = "conflicts", workspace = current, itemKind = kind, id = id, conflict = nil }
    render()
    loadScreen()
end

local function closeScreen()
    screen = screen ~= nil and screen.back or nil
    render()
end

local function openSearchResult(result)
    query = ""
    searchResults = nil
    searchFocusRev += 1
    if result.workspace ~= current then
        current = result.workspace
        todoList, noteList = nil, nil
    end
    view = result.kind == "note" and "notes" or "todos"
    persist()
    loadView()
    if result.kind == "note" then
        openNote(result.workspace, result.id)
    else
        openTodo(result.workspace, result.id)
    end
end

local function openRowMenu(row)
    local entries = { { kind = "header", label = shorten(row.text) } }
    if hasAction(row, "edit") then
        table.insert(entries, { id = "edit", label = "Edit text" })
        table.insert(entries, { id = "details", label = "Details…" })
    end
    if hasAction(row, "complete") then
        table.insert(entries, { id = "complete", label = "Mark as done" })
    elseif hasAction(row, "reopen") then
        table.insert(entries, { id = "reopen", label = "Mark as to do" })
    end
    if hasAction(row, "set_due") then
        table.insert(entries, { id = "due", label = row.due ~= nil and "Change due date…" or "Set due date…" })
    end
    if hasAction(row, "resolve_conflict") then
        table.insert(entries, { id = "conflict", label = "Resolve conflict…" })
    end
    if hasAction(row, "set_priority") then
        table.insert(entries, { kind = "separator" })
        table.insert(entries, { kind = "header", label = "Priority" })
        for _, priority in ipairs({ "high", "medium", "low" }) do
            local selected = row.priority == priority
            table.insert(entries, { id = "prio-" .. priority, label = (selected and "● " or "") .. PRIORITY_LABEL[priority] })
        end
    end
    if hasAction(row, "move_workspace") and #workspaces > 1 then
        table.insert(entries, { kind = "separator" })
        table.insert(entries, { kind = "header", label = "Move to" })
        for _, workspace in ipairs(workspaces) do
            if workspace.name ~= current then
                table.insert(entries, { id = "move-" .. workspace.name, label = workspace.name })
            end
        end
    end
    table.insert(entries, { kind = "separator" })
    table.insert(entries, { id = "delete", label = "Delete todo" })
    panel.openContextMenu({ onActivate = "onRowMenu", context = row.id, items = entries })
end

local function openNoteMenu(row)
    local entries = { { kind = "header", label = shorten(row.title) }, { id = "open", label = "Open" } }
    if hasAction(row, "edit") then
        table.insert(entries, { id = "edit", label = "Edit" })
    end
    if hasAction(row, "resolve_conflict") then
        table.insert(entries, { id = "conflict", label = "Resolve conflict…" })
    end
    if hasAction(row, "move_workspace") and #workspaces > 1 then
        table.insert(entries, { kind = "separator" })
        table.insert(entries, { kind = "header", label = "Move to" })
        for _, workspace in ipairs(workspaces) do
            if workspace.name ~= current then
                table.insert(entries, { id = "move-" .. workspace.name, label = workspace.name })
            end
        end
    end
    table.insert(entries, { kind = "separator" })
    table.insert(entries, { id = "delete", label = "Delete note" })
    panel.openContextMenu({ onActivate = "onNoteMenu", context = row.id, items = entries })
end

local function openWorkspaceMenu(workspace)
    local mute = workspace.mute
    local entries = {
        { kind = "header", label = workspace.name },
        { id = "rename", label = "Rename…" },
        { id = "new", label = "New workspace…" },
        { kind = "separator" },
        { kind = "header", label = mute.muted and shorten(mute.label) or "Mute" },
    }
    if mute.muted then
        table.insert(entries, { id = "unmute", label = "Unmute" })
    end
    for _, option in ipairs(mute.options) do
        table.insert(entries, { id = "mute:" .. option["until"], label = option.label })
    end
    table.insert(entries, { id = "mute-custom", label = "Custom…" })
    table.insert(entries, { id = "active-hours", label = mute.schedule ~= nil and shorten("Active hours: " .. mute.schedule.label) or "Active hours…" })
    table.insert(entries, { kind = "separator" })
    table.insert(entries, { id = "delete", label = "Delete workspace…" })
    panel.openContextMenu({ onActivate = "onWorkspaceMenu", context = workspace.name, items = entries })
end

local function glyphButton(key, glyph, tooltip, onClick, variant)
    return ui.button({ key = key, glyph = glyph, variant = variant or "ghost", tooltip = tooltip, onClick = onClick })
end

local function fixedLabel(key, text, width, color, justify)
    return ui.row({ key = key, width = width, minWidth = width, justify = justify or "start" }, {
        ui.label({ text = text, fontSize = 11, maxLines = 1, maxWidth = width, color = color }),
    })
end

local function textArea(props)
    local height = props.height
    props.height = nil
    props.multiline = true
    props.frameVisible = false
    props.flexGrow = 1
    return ui.column({
        key = props.key .. "-frame",
        height = height,
        padding = tokens.size.space.md,
        radius = tokens.size.radius.md,
        fill = "surface_container",
        border = "outline_variant",
        borderWidth = 1,
    }, { ui.input(props) })
end

local function editRow(id)
    return ui.row({ key = "row-" .. id .. "-edit", gap = ROW_GAP, align = "center" }, {
        ui.input({
            key = "text-" .. id,
            value = draftText,
            placeholder = "What needs doing?",
            focus = true,
            flexGrow = 1,
            onChange = function(value)
                draftText = value
            end,
            onSubmit = function(value)
                draftText = value
                commitEdit()
            end,
        }),
        glyphButton("commit-" .. id, "check", "Save (Enter)", commitEdit, "primary"),
        glyphButton("cancel-" .. id, "x", "Cancel", function()
            editingId = nil
            render()
        end),
    })
end

local function duePill(row)
    local color = row.due.status ~= nil and tokens.color.status[row.due.status] or tokens.color.text.done
    local text = row.snoozed_until ~= nil and row.snoozed_until.label or row.due.label
    return ui.row({
        key = "due-" .. row.id .. "-" .. (row.due.status or "none"),
        paddingH = tokens.size.space.sm,
        paddingV = 3,
        radius = tokens.size.radius.md,
        fill = color .. "/0.15",
    }, {
        ui.label({ text = text, fontSize = tokens.size.font.caption, fontWeight = "semibold", maxLines = 1, color = color }),
    })
end

local function indicator(key, glyph, color, tooltip)
    return ui.row({ key = key, tooltip = tooltip }, {
        ui.glyph({ name = glyph, size = tokens.size.icon.sm, color = color or tokens.color.text.secondary }),
    })
end

local function todoRow(row, manual, note)
    local id = row.id
    if editingId == id then
        return editRow(id)
    end
    local open = not row.done
    local children = {}
    if manual and open then
        table.insert(children, ui.dragSource({
            key = "grip-" .. id,
            dragType = DRAG_TYPE,
            payload = id,
            previewAncestor = 1,
            liftFromLayout = true,
            width = GRIP_W,
            height = GRIP_W,
            align = "center",
            justify = "center",
            tooltip = "Drag to reorder",
        }, {
            ui.glyph({ name = tokens.icon.ui.grip, size = 14, color = tokens.color.text.secondary }),
        }))
    end
    table.insert(children, ui.row({
        key = "done-" .. id .. (row.done and "-on" or ""),
        width = GLYPH_BTN_W,
        height = GLYPH_BTN_W,
        align = "center",
        justify = "center",
        radius = tokens.size.radius.md,
        tooltip = row.done and "Mark as to do" or "Mark as done",
        onClick = function()
            setDone(row, open)
        end,
    }, {
        ui.glyph({
            name = row.done and tokens.icon.item.done or tokens.icon.kind.todo,
            size = tokens.size.icon.md,
            color = row.done and tokens.color.text.done or tokens.color.priority[row.priority],
        }),
    }))
    table.insert(children, ui.button({
        key = "view-" .. id,
        text = row.done and strike(row.text) or row.text,
        variant = "ghost",
        contentAlign = "start",
        tooltip = row.text,
        flexGrow = 1,
        onClick = function()
            openTodo(current, id)
        end,
        onRightClick = function()
            openRowMenu(row)
        end,
    }))
    if row.conflict then
        table.insert(children, indicator("conflict-" .. id, tokens.icon.item.conflict, tokens.color.text.conflict, "Conflicting versions"))
    end
    if row.issues ~= nil and #row.issues > 0 then
        table.insert(children, indicator("issues-" .. id, tokens.icon.item.issue, tokens.color.text.issue, table.concat(row.issues, "\n")))
    end
    if row.has_details then
        table.insert(children, indicator("details-" .. id, tokens.icon.item.details, nil, "Has details"))
    end
    if note ~= nil then
        table.insert(children, ui.label({ text = note, fontSize = tokens.size.font.caption, maxLines = 1, color = tokens.color.text.secondary }))
    end
    if row.due ~= nil then
        table.insert(children, duePill(row))
    end
    return ui.row({
        key = "row-" .. id .. (row.done and "-done" or "") .. (manual and "-m" or ""),
        gap = ROW_GAP,
        align = "center",
        paddingH = tokens.size.space.xs,
    }, children)
end

local function insertionZone(gap)
    return ui.dropZone({
        key = "gap-" .. gap,
        accepts = { DRAG_TYPE },
        value = tostring(gap),
        onDrop = "onTodoDrop",
        height = 3,
        radius = 6,
        expandOnDrag = true,
        hitSlop = 28,
    })
end

local function emptyBody(text, action)
    local children = { ui.label({ text = text, color = tokens.color.text.secondary }) }
    if action ~= nil then
        table.insert(children, action)
    end
    return ui.column({ key = "empty", height = 120, flexGrow = 1, gap = 12, align = "center", justify = "center" }, children)
end

local function card(key, rows)
    local children = {}
    for index, row in ipairs(rows) do
        if index > 1 and row.divider ~= false then
            table.insert(children, ui.separator({ key = key .. "-sep-" .. index, color = "outline_variant/0.5" }))
        end
        table.insert(children, row.node)
    end
    return ui.column({
        key = key,
        gap = 2,
        padding = tokens.size.space.xs,
        radius = tokens.size.radius.lg,
        fill = "surface_container",
    }, children)
end

local function laterHeader(later)
    return ui.row({
        key = "later-toggle-" .. tostring(showLater),
        gap = tokens.size.space.xs,
        align = "center",
        paddingH = tokens.size.space.sm,
        paddingV = tokens.size.space.xs,
        onClick = "onShowLaterToggle",
    }, {
        ui.label({
            text = #later .. " later · next " .. later[1].show_from.from.label,
            fontSize = tokens.size.font.caption,
            fontWeight = "semibold",
            color = tokens.color.text.secondary,
        }),
        ui.glyph({ name = showLater and tokens.icon.ui.collapse or tokens.icon.ui.expand, size = tokens.size.icon.sm, color = tokens.color.text.secondary }),
    })
end

local function doneHeader(count)
    return ui.row({ key = "done-header", gap = ROW_GAP, align = "center", paddingH = tokens.size.space.sm }, {
        ui.row({
            key = "done-toggle-" .. tostring(hideDone),
            gap = tokens.size.space.xs,
            align = "center",
            flexGrow = 1,
            paddingV = tokens.size.space.xs,
            onClick = "onHideDoneToggle",
        }, {
            ui.label({ text = "Done (" .. count .. ")", fontSize = tokens.size.font.caption, fontWeight = "semibold", color = tokens.color.text.secondary }),
            ui.glyph({ name = hideDone and tokens.icon.ui.expand or tokens.icon.ui.collapse, size = tokens.size.icon.sm, color = tokens.color.text.secondary }),
        }),
        glyphButton("clear-done", tokens.icon.action.delete, "Delete every done todo", "onClearDone"),
    })
end

local function todoBody()
    if todoList == nil then
        return emptyBody("Loading…")
    end
    local manual = todoList.sort == "manual"
    local open = {}
    if editingId == "new" then
        table.insert(open, { node = editRow("new") })
    end
    for index, row in ipairs(todoList.open) do
        if manual then
            table.insert(open, { node = insertionZone(index), divider = false })
        end
        table.insert(open, { node = todoRow(row, manual), divider = not manual or index > 1 })
    end
    if manual and #todoList.open > 0 then
        table.insert(open, { node = insertionZone(#todoList.open + 1), divider = false })
    end
    local sections = {}
    if #open > 0 then
        table.insert(sections, card("open-card", open))
    end
    if #todoList.later > 0 then
        table.insert(sections, laterHeader(todoList.later))
        if showLater then
            local later = {}
            for _, row in ipairs(todoList.later) do
                table.insert(later, { node = todoRow(row, false, "from " .. row.show_from.from.label) })
            end
            table.insert(sections, card("later-card", later))
        end
    end
    if #todoList.done > 0 then
        table.insert(sections, doneHeader(#todoList.done))
        if not hideDone then
            local done = {}
            for _, row in ipairs(todoList.done) do
                table.insert(done, { node = todoRow(row, false) })
            end
            table.insert(sections, card("done-card", done))
        end
    end
    if #sections == 0 then
        return emptyBody("Nothing to do. Add a todo with + or N.")
    end
    if #open == 0 then
        table.insert(sections, 1, emptyBody(#todoList.later > 0 and "Nothing to do right now." or "All todos are done."))
    end
    return ui.scroll({ key = "todos", flexGrow = 1, gap = tokens.size.space.sm }, sections)
end

local function noteRow(row)
    local id = row.id
    local children = {
        ui.glyph({ name = tokens.icon.kind.note, size = tokens.size.icon.md, color = tokens.color.text.secondary }),
    }
    local fixed = tokens.size.icon.md + ROW_GAP
    local trailing = {}
    if row.checklist ~= nil then
        table.insert(trailing, fixedLabel("check-" .. id, row.checklist.done .. "/" .. row.checklist.total, 40, tokens.color.text.secondary, "end"))
        fixed += 40 + ROW_GAP
    end
    table.insert(trailing, fixedLabel("updated-" .. id, row.updated.label, DUE_LABEL_W, tokens.color.text.secondary, "end"))
    fixed += DUE_LABEL_W + ROW_GAP
    local buttons = 1
    if row.conflict then
        table.insert(trailing, glyphButton("conflict-" .. id, tokens.icon.item.conflict, "Conflicting versions: resolve", function()
            openConflicts("note", id)
        end, "destructive"))
        buttons += 1
    end
    table.insert(trailing, glyphButton("delete-" .. id, tokens.icon.action.delete, "Delete", function()
        deleteItem("note", id)
    end))
    local width = CONTENT_W - fixed - buttons * (GLYPH_BTN_W + ROW_GAP)
    table.insert(children, ui.column({ key = "text-" .. id, gap = 0, width = width }, {
        ui.button({
            key = "open-" .. id,
            text = row.title ~= "" and row.title or "Untitled",
            variant = "ghost",
            contentAlign = "start",
            width = width,
            onClick = function()
                openNote(current, id)
            end,
            onRightClick = function()
                openNoteMenu(row)
            end,
        }),
        row.excerpt ~= "" and ui.row({ key = "excerpt-" .. id, paddingH = 12 }, {
            ui.label({
                text = row.excerpt,
                fontSize = 11,
                maxLines = 1,
                maxWidth = width - 24,
                color = tokens.color.text.secondary,
            }),
        }) or nil,
    }))
    for _, node in ipairs(trailing) do
        table.insert(children, node)
    end
    return ui.row({ key = "note-" .. id, gap = ROW_GAP, align = "center" }, children)
end

local function noteBody()
    if noteList == nil then
        return emptyBody("Loading…")
    end
    if #noteList.notes == 0 then
        return emptyBody("No notes yet. Add one with + or N.")
    end
    local rows = {}
    for _, row in ipairs(noteList.notes) do
        table.insert(rows, noteRow(row))
    end
    return ui.scroll({ key = "notes", flexGrow = 1, gap = 6 }, rows)
end

local function searchBody()
    if #searchResults == 0 then
        return emptyBody("No matches for “" .. query .. "”.")
    end
    local rows = {}
    for index, result in ipairs(searchResults) do
        local title = {}
        for part, segment in ipairs(result.title) do
            table.insert(title, ui.label({
                key = "seg-" .. index .. "-" .. part,
                text = result.done and strike(segment.text) or segment.text,
                color = segment.highlight and tokens.color.text.highlight or tokens.color.text.primary,
                fontWeight = segment.highlight and "bold" or nil,
            }))
        end
        local lines = { ui.row({ gap = 0, align = "center" }, title) }
        if result.snippet ~= nil then
            table.insert(lines, ui.label({ text = result.snippet, fontSize = 11, maxLines = 1, color = tokens.color.text.secondary }))
        end
        table.insert(rows, ui.row({
            key = "hit-" .. index .. "-" .. result.id,
            gap = ROW_GAP,
            align = "center",
            paddingV = 4,
            radius = tokens.size.radius.md,
            onClick = function()
                openSearchResult(result)
            end,
        }, {
            ui.glyph({ name = tokens.icon.kind[result.kind], size = tokens.size.icon.md, color = tokens.color.text.secondary }),
            ui.label({ text = result.workspace, fontSize = 11, width = 96, maxLines = 1, color = tokens.color.text.secondary }),
            ui.column({ gap = 2, flexGrow = 1 }, lines),
        }))
    end
    return ui.scroll({ key = "search", flexGrow = 1, gap = 4 }, rows)
end

local function backHeader(title, extra)
    local children = {
        glyphButton("back", "arrow-left", "Back", closeScreen),
        ui.label({ text = shorten(title), fontSize = tokens.size.font.title, fontWeight = "bold", flexGrow = 1 }),
    }
    for _, node in ipairs(extra or {}) do
        table.insert(children, node)
    end
    return ui.row({ key = "back-header", gap = ROW_GAP, align = "center" }, children)
end

local function timeSelects(key, time)
    return {
        ui.select({
            key = key .. "-hour",
            width = TIME_SELECT_W,
            options = HOUR_OPTIONS,
            selectedIndex = time.hour,
            onChange = function(index)
                time.hour = tonumber(index) or 0
                screen.error = nil
                render()
            end,
        }),
        ui.label({ text = ":" }),
        ui.select({
            key = key .. "-min",
            width = TIME_SELECT_W,
            options = MINUTE_OPTIONS,
            selectedIndex = time.minute,
            onChange = function(index)
                time.minute = tonumber(index) or 0
                screen.error = nil
                render()
            end,
        }),
    }
end

local function durationRow()
    return ui.row({ key = "mute-for", gap = ROW_GAP, align = "center" }, {
        ui.label({ text = "Mute for", flexGrow = 1 }),
        ui.input({
            key = "mute-amount",
            value = screen.amount,
            placeholder = "3",
            focus = true,
            width = TIME_SELECT_W,
            onChange = function(value)
                screen.amount = value
            end,
            onSubmit = function(value)
                screen.amount = value
                onMuteFor()
            end,
        }),
        ui.select({
            key = "mute-unit",
            width = 2 * TIME_SELECT_W,
            options = DURATION_UNITS,
            selectedIndex = screen.unit,
            onChange = function(index)
                screen.unit = tonumber(index) or 0
                render()
            end,
        }),
        ui.button({ key = "mute-for-save", text = "Mute", variant = "primary", onClick = "onMuteFor" }),
    })
end

local function pickerView()
    local draft = screen.draft
    local weekdays = {}
    for index, name in ipairs(calendar.WEEKDAYS) do
        weekdays[index] = ui.row({ key = "weekday-" .. index, width = CELL_W, minWidth = CELL_W, justify = "center" }, {
            ui.label({ text = name, fontSize = 11, color = tokens.color.text.secondary }),
        })
    end
    local weeks = {}
    for r, week in ipairs(calendar.monthGrid(draft.year, draft.month)) do
        local cells = {}
        for c, day in ipairs(week) do
            if day == 0 then
                cells[c] = ui.box({ key = "blank-" .. r .. "-" .. c, width = CELL_W, height = CELL_H })
            else
                cells[c] = ui.button({
                    key = "day-" .. day,
                    text = tostring(day),
                    width = CELL_W,
                    height = CELL_H,
                    variant = day == draft.day and "primary" or "ghost",
                    onClick = function()
                        draft.day = day
                        screen.error = nil
                        render()
                    end,
                })
            end
        end
        weeks[r] = ui.row({ key = "week-" .. r, gap = 4, justify = "center" }, cells)
    end

    local timeRow = {
        ui.toggle({
            key = "pick-allday",
            checked = draft.allDay,
            onChange = function(value)
                draft.allDay = value == "true"
                screen.error = nil
                render()
            end,
        }),
        ui.label({ text = "All day", flexGrow = 1 }),
    }
    if not draft.allDay then
        for _, node in ipairs(timeSelects("pick", draft)) do
            table.insert(timeRow, node)
        end
    end

    local buttons = {
        ui.button({ key = "pick-save", text = screen.mute and "Mute until then" or "Save", variant = "primary", onClick = "onPickerSave" }),
        ui.button({ key = "pick-cancel", text = "Cancel", variant = "ghost", onClick = closeScreen }),
    }
    local chosen = nil
    if screen.showFrom then
        chosen = screen.row.show_from
    elseif not screen.mute then
        chosen = screen.row.due
    end
    if chosen ~= nil then
        table.insert(buttons, ui.button({ key = "pick-clear", text = "Remove date", variant = "destructive", onClick = "onPickerClear" }))
    end

    local parts = { backHeader(screen.mute and "Mute " .. screen.workspace or screen.row.text) }
    if screen.mute then
        table.insert(parts, durationRow())
        table.insert(parts, ui.label({ key = "mute-until", text = "Or mute until", fontSize = tokens.size.font.caption, fontWeight = "semibold", color = tokens.color.text.secondary }))
    end
    table.insert(parts, ui.row({ gap = ROW_GAP, align = "center" }, {
        glyphButton("pick-prev", "chevron-left", "Previous month", function()
            draft.year, draft.month = calendar.shiftMonth(draft.year, draft.month, -1)
            draft.day = math.min(draft.day, calendar.daysInMonth(draft.year, draft.month))
            render()
        end),
        ui.label({ text = calendar.MONTHS[draft.month] .. " " .. draft.year, flexGrow = 1, textAlign = "center" }),
        glyphButton("pick-next", "chevron-right", "Next month", function()
            draft.year, draft.month = calendar.shiftMonth(draft.year, draft.month, 1)
            draft.day = math.min(draft.day, calendar.daysInMonth(draft.year, draft.month))
            render()
        end),
    }))
    table.insert(parts, ui.row({ gap = 4, justify = "center" }, weekdays))
    table.insert(parts, ui.column({ gap = 4, align = "center" }, weeks))
    table.insert(parts, screen.showFrom and ui.label({ key = "pick-show-from", text = "Show from this day", color = tokens.color.text.secondary })
        or ui.row({ gap = ROW_GAP, align = "center" }, timeRow))
    if #screen.snooze > 0 then
        local options = { ui.glyph({ name = tokens.icon.action.snooze, size = tokens.size.icon.md }), ui.label({ text = "Snooze" }) }
        for index, option in ipairs(screen.snooze) do
            table.insert(options, ui.button({
                key = "snooze-" .. index,
                text = option.label,
                variant = "outline",
                controlSize = "sm",
                onClick = function()
                    local id = screen.id
                    screen = nil
                    act({ op = "snooze", workspace = current, id = id, ["until"] = option["until"] })
                end,
            }))
        end
        table.insert(parts, ui.row({ key = "snooze", gap = ROW_GAP, align = "center" }, options))
    end
    if screen.error ~= nil then
        table.insert(parts, ui.label({ text = screen.error, color = "error" }))
    end
    table.insert(parts, ui.row({ gap = ROW_GAP, justify = "end" }, buttons))
    return parts
end

local function pill(key, selected, onClick, children)
    return ui.row({
        key = key .. (selected and "-on" or ""),
        gap = tokens.size.space.xs,
        align = "center",
        paddingH = tokens.size.space.md,
        paddingV = 6,
        radius = 999,
        fill = selected and "secondary_container" or "surface_container",
        onClick = onClick,
    }, children)
end

local function section(key, title, children, more)
    local rows = {
        ui.label({ text = title, fontSize = tokens.size.font.caption, fontWeight = "semibold", color = tokens.color.text.secondary }),
        ui.row({ key = key .. "-items", gap = tokens.size.space.sm, align = "center" }, children),
    }
    if more ~= nil then
        table.insert(rows, ui.row({ key = key .. "-more", gap = tokens.size.space.sm, align = "center" }, more))
    end
    return ui.column({ key = key, gap = tokens.size.space.sm }, rows)
end

local function activeHoursView()
    local days = {}
    for index, day in ipairs(DAYS) do
        table.insert(days, pill("active-" .. day, screen.days[day] == true, function()
            screen.days[day] = not screen.days[day]
            screen.error = nil
            render()
        end, {
            ui.label({ text = calendar.WEEKDAYS[index], fontSize = tokens.size.font.caption }),
        }))
    end
    local hours = {
        ui.toggle({
            key = "active-allday",
            checked = screen.allDay,
            onChange = function(value)
                screen.allDay = value == "true"
                screen.error = nil
                render()
            end,
        }),
        ui.label({ text = "All day", flexGrow = 1 }),
    }
    if not screen.allDay then
        for _, node in ipairs(timeSelects("active-start", screen.start)) do
            table.insert(hours, node)
        end
        table.insert(hours, ui.label({ text = "–" }))
        for _, node in ipairs(timeSelects("active-end", screen.finish)) do
            table.insert(hours, node)
        end
    end
    local buttons = {
        ui.button({ key = "active-save", text = "Save", variant = "primary", onClick = "onActiveHoursSave" }),
        ui.button({ key = "active-cancel", text = "Cancel", variant = "ghost", onClick = closeScreen }),
    }
    if screen.schedule ~= nil then
        table.insert(buttons, ui.button({ key = "active-remove", text = "Remove", variant = "destructive", onClick = "onActiveHoursRemove" }))
    end
    local parts = {
        backHeader("Active hours · " .. screen.workspace),
        ui.label({
            key = "active-current",
            text = screen.schedule ~= nil and "Now: " .. screen.schedule.label or "No active hours set.",
            color = tokens.color.text.secondary,
        }),
        ui.label({
            key = "active-explain",
            text = "Unmuted only on these days within these hours; muted at all other times.",
            fontSize = tokens.size.font.caption,
            maxWidth = CONTENT_W,
            color = tokens.color.text.secondary,
        }),
        section("active-days", "Days", days),
        section("active-hours", "Hours", hours),
    }
    if screen.error ~= nil then
        table.insert(parts, ui.label({ text = screen.error, color = "error" }))
    end
    table.insert(parts, ui.spacer({ key = "active-gap", flexGrow = 1 }))
    table.insert(parts, ui.row({ key = "active-buttons", gap = ROW_GAP, justify = "end" }, buttons))
    return parts
end

local function todoDetailsView(detail, workspace, id)
    if screen.editingDetails or detail.details == "" then
        return textArea({
            key = "todo-details-" .. id .. "-" .. screen.rev,
            value = screen.details,
            placeholder = "Add details (Markdown)",
            height = 160,
            onChange = function(value)
                screen.details = value
                screen.editingDetails = true
                render()
            end,
            onSubmit = "onTodoSave",
        })
    end
    local padding = tokens.size.space.md
    return ui.column({
        key = "todo-details-view-" .. id,
        height = 160,
        padding = padding,
        radius = tokens.size.radius.md,
        fill = "surface_container",
        border = "outline_variant",
        borderWidth = 1,
    }, {
        ui.scroll({ key = "todo-details-blocks-" .. id, flexGrow = 1, gap = 8 }, blocks.render(detail.details_blocks, CONTENT_W - 2 * (padding + 1), function(index, checked)
            act({ op = "set_check", workspace = workspace, kind = "todo", id = id, index = index, checked = checked })
        end, formula)),
    })
end

local function todoView()
    local detail = screen.detail
    local workspace, id = screen.workspace, screen.id
    local extra = {}
    if not screen.editingDetails and detail.details ~= "" then
        table.insert(extra, glyphButton("todo-details-edit", tokens.icon.action.edit, "Edit details", function()
            screen.editingDetails = true
            screen.details = detail.details
            screen.rev += 1
            render()
        end))
    end
    table.insert(extra, glyphButton("todo-delete", tokens.icon.action.delete, "Delete", function()
        screen = nil
        act({ op = "delete", workspace = workspace, kind = "todo", id = id })
    end, "destructive"))
    local parts = {
        backHeader("Todo", extra),
        ui.input({
            key = "todo-text-" .. id .. "-" .. screen.rev,
            value = screen.text,
            placeholder = "What needs doing?",
            fontSize = tokens.size.font.heading,
            onChange = function(value)
                screen.text = value
                render()
            end,
        }),
        todoDetailsView(detail, workspace, id),
    }
    if screen.editingDetails or noctalia.string.trim(screen.text) ~= detail.text or screen.details ~= detail.details then
        table.insert(parts, ui.row({ key = "todo-edit-buttons", gap = ROW_GAP }, {
            ui.button({ key = "todo-save", text = "Save", variant = "primary", tooltip = "Ctrl+Enter", onClick = "onTodoSave" }),
            ui.button({ key = "todo-revert", text = "Cancel", variant = "ghost", onClick = "onTodoRevert" }),
        }))
    end

    local priorities = {}
    for _, priority in ipairs({ "low", "medium", "high" }) do
        table.insert(priorities, pill("prio-" .. priority, detail.priority == priority, function()
            act({ op = "set_priority", workspace = workspace, id = id, priority = priority })
        end, {
            ui.box({ width = 10, height = 10, radius = 5, fill = tokens.color.priority[priority] }),
            ui.label({ text = PRIORITY_LABEL[priority], fontSize = tokens.size.font.caption }),
        }))
    end
    table.insert(parts, section("prio", "Priority", priorities))

    local due = detail.due
    local dueColor = due ~= nil and due.status ~= nil and tokens.color.status[due.status] or tokens.color.text.secondary
    local dues = {
        pill("due-set", due ~= nil, function()
            openPicker(detail)
        end, {
            ui.glyph({ name = due ~= nil and tokens.icon.item.due or tokens.icon.action.set_due, size = tokens.size.icon.sm, color = dueColor }),
            ui.label({ text = due ~= nil and due.label or "Set a due date", fontSize = tokens.size.font.caption, color = dueColor }),
        }),
    }
    if due ~= nil then
        table.insert(dues, pill("due-clear", false, function()
            act({ op = "set_due", workspace = workspace, id = id }, { "due" })
        end, {
            ui.glyph({ name = tokens.icon.ui.close, size = tokens.size.icon.sm }),
        }))
    end
    table.insert(parts, section("due", "Due", dues))

    if not detail.done and due ~= nil and #detail.snooze_options > 0 then
        local snoozes = {}
        for index, option in ipairs(detail.snooze_options) do
            table.insert(snoozes, pill("snooze-" .. index, false, function()
                act({ op = "snooze", workspace = workspace, id = id, ["until"] = option["until"] })
            end, {
                ui.glyph({ name = tokens.icon.action.snooze, size = tokens.size.icon.sm }),
                ui.label({ text = option.label, fontSize = tokens.size.font.caption }),
            }))
        end
        local title = detail.snoozed_until ~= nil and "Snoozed until " .. detail.snoozed_until.label or "Snooze"
        table.insert(parts, section("snooze", title, snoozes))
    end

    if hasAction(detail, "set_show_from") then
        local shown = detail.show_from
        local presets = {}
        for index, option in ipairs(detail.show_from_options) do
            table.insert(presets, pill("show-from-" .. index, shown ~= nil and shown.value == option.value, function()
                act({ op = "set_show_from", workspace = workspace, id = id, show_from = option.value })
            end, {
                ui.label({ text = option.label, fontSize = tokens.size.font.caption }),
            }))
        end
        local choices = {
            pill("show-from-pick", false, function()
                openShowFromPicker(detail)
            end, {
                ui.glyph({ name = tokens.icon.action.set_due, size = tokens.size.icon.sm }),
                ui.label({ text = "Pick a date…", fontSize = tokens.size.font.caption }),
            }),
        }
        if shown ~= nil then
            table.insert(choices, pill("show-from-clear", false, function()
                act({ op = "set_show_from", workspace = workspace, id = id }, { "show_from" })
            end, {
                ui.glyph({ name = tokens.icon.ui.close, size = tokens.size.icon.sm }),
                ui.label({ text = "Clear", fontSize = tokens.size.font.caption }),
            }))
        end
        local title = "Show from"
        if shown ~= nil then
            title = shown.from ~= nil and "Shown from " .. shown.from.label or "Show " .. shown.label
        end
        if #presets == 0 then
            table.insert(parts, section("show-from", title, choices))
        else
            table.insert(parts, section("show-from", title, presets, choices))
        end
    end

    if #workspaces > 1 then
        local targets = {}
        for _, target in ipairs(workspaces) do
            if target.name ~= workspace then
                table.insert(targets, pill("move-" .. target.name, false, function()
                    screen = nil
                    act({ op = "move_to_workspace", workspace = workspace, kind = "todo", id = id, to = target.name })
                end, {
                    ui.glyph({ name = tokens.icon.item.workspace, size = tokens.size.icon.sm }),
                    ui.label({ text = target.name, fontSize = tokens.size.font.caption }),
                }))
            end
        end
        table.insert(parts, section("move", "Move to", targets))
    end

    table.insert(parts, ui.spacer({ key = "todo-gap", flexGrow = 1 }))
    table.insert(parts, ui.row({ key = "todo-footer", gap = ROW_GAP, align = "center" }, {
        ui.label({
            text = "Created " .. detail.created.label .. " · updated " .. detail.updated.label,
            fontSize = tokens.size.font.caption,
            color = tokens.color.text.secondary,
            flexGrow = 1,
        }),
        detail.done and ui.button({
            key = "todo-reopen",
            glyph = tokens.icon.action.reopen,
            text = "Reopen",
            variant = "secondary",
            onClick = function()
                act({ op = "reopen", workspace = workspace, id = id })
            end,
        }) or ui.button({
            key = "todo-complete",
            glyph = tokens.icon.action.complete,
            text = "Done",
            variant = "primary",
            onClick = function()
                screen = nil
                act({ op = "complete", workspace = workspace, id = id }, nil, chimeComplete)
            end,
        }),
    }))
    return parts
end

local function noteView()
    if screen.editing then
        return {
            backHeader(screen.id == nil and "New note" or "Edit note"),
            textArea({
                key = "note-body-" .. (screen.id or "new"),
                value = screen.draft,
                placeholder = "# Title\n\nWrite in Markdown; - [ ] adds a checklist item",
                focus = true,
                height = 380,
                onChange = function(value)
                    screen.draft = value
                end,
                onSubmit = "onNoteSave",
            }),
            ui.row({ gap = ROW_GAP, justify = "end" }, {
                ui.button({ key = "note-save", text = "Save", variant = "primary", tooltip = "Ctrl+Enter", onClick = "onNoteSave" }),
                ui.button({ key = "note-cancel", text = "Cancel", variant = "ghost", onClick = "onNoteCancel" }),
            }),
        }
    end
    local note = screen.note
    if note == nil then
        return { backHeader("Note"), emptyBody("Loading…") }
    end
    local extra = {}
    if note.conflict then
        table.insert(extra, glyphButton("note-conflict", tokens.icon.item.conflict, "Conflicting versions: resolve", function()
            openConflicts("note", note.id)
        end, "destructive"))
    end
    table.insert(extra, glyphButton("note-edit", tokens.icon.action.edit, "Edit", function()
        screen.editing = true
        screen.draft = note.body
        render()
    end))
    table.insert(extra, glyphButton("note-delete", tokens.icon.action.delete, "Delete", function()
        screen = nil
        deleteItem("note", note.id)
    end))
    local workspace, id = screen.workspace, note.id
    local body = blocks.render(note.blocks, CONTENT_W, function(index, checked)
        act({ op = "set_check", workspace = workspace, kind = "note", id = id, index = index, checked = checked })
    end, formula)
    return {
        backHeader(note.title ~= "" and note.title or "Untitled", extra),
        ui.scroll({ key = "note-blocks-" .. id, flexGrow = 1, gap = 8 }, body),
    }
end

local function versionCard(title, version, keep)
    local facts = {}
    if version.done ~= nil then
        table.insert(facts, version.done and "Done" or "Open")
    end
    if version.priority ~= nil then
        table.insert(facts, PRIORITY_LABEL[version.priority] .. " priority")
    end
    if version.due ~= nil then
        table.insert(facts, "Due " .. version.due.label)
    end
    table.insert(facts, "Updated " .. version.updated.label)
    return ui.column({ key = "version-" .. keep, gap = 6, padding = 10, radius = tokens.size.radius.md, border = "outline_variant", borderWidth = 1 }, {
        ui.row({ gap = ROW_GAP, align = "center" }, {
            ui.label({ text = title, fontWeight = "bold", flexGrow = 1 }),
            ui.button({
                key = "keep-" .. keep,
                text = "Keep this",
                variant = "primary",
                controlSize = "sm",
                onClick = function()
                    local conflict = screen.conflict
                    act({ op = "resolve_conflict", workspace = screen.workspace, kind = conflict.kind, id = conflict.id, keep = keep })
                end,
            }),
        }),
        ui.label({ text = version.title, maxWidth = CONTENT_W - 20 }),
        ui.label({ text = table.concat(facts, " · "), fontSize = 11, color = tokens.color.text.secondary }),
        noctalia.string.trim(version.body) ~= version.title
                and ui.label({ text = version.body, fontSize = 12, maxLines = 6, maxWidth = CONTENT_W - 20, color = tokens.color.text.secondary })
            or nil,
    })
end

local function conflictView()
    local conflict = screen.conflict
    if conflict == nil then
        return { backHeader("Conflict"), emptyBody("Loading…") }
    end
    local cards = {}
    if conflict.current ~= nil then
        table.insert(cards, versionCard("Current version", conflict.current, "current"))
    end
    for _, copy in ipairs(conflict.copies) do
        table.insert(cards, versionCard("Other version · " .. copy.conflicted_at.label, copy, copy.file))
    end
    return {
        backHeader("Resolve conflict"),
        ui.label({ text = "Pick the version to keep; the others are deleted.", color = tokens.color.text.secondary }),
        ui.scroll({ key = "conflict-cards", flexGrow = 1, gap = 10 }, cards),
    }
end

local function workspaceTabs()
    local tabs = {}
    for _, workspace in ipairs(workspaces) do
        local mute = workspace.mute
        local badge = workspace.overdue + workspace.due_today
        local text = workspace.name .. (badge > 0 and " · " .. badge or "")
        local glyph = workspace.conflicts > 0 and tokens.icon.item.conflict or nil
        local summary = plural(workspace.open, "open todo")
        if mute.muted then
            glyph = tokens.icon.item.muted
            summary = mute.label
        end
        table.insert(tabs, ui.button({
            key = "ws-" .. workspace.name .. (workspace.name == current and "-on" or ""),
            text = text,
            glyph = glyph,
            variant = workspace.name == current and "secondary" or "ghost",
            selected = workspace.name == current,
            controlSize = "sm",
            opacity = mute.muted and MUTED_OPACITY or 1,
            tooltip = summary .. " · " .. plural(workspace.notes, "note") .. " · right-click for more",
            onClick = function()
                selectWorkspace(workspace.name)
            end,
            onRightClick = function()
                openWorkspaceMenu(workspace)
            end,
        }))
    end
    table.insert(tabs, glyphButton("ws-new", "folder-plus", "New workspace", function()
        strip = { kind = "new_workspace" }
        stripText = ""
        render()
    end))
    return ui.row({ key = "workspaces", gap = 4, align = "center" }, tabs)
end

local function stripRow()
    if strip == nil then
        return nil
    end
    if strip.kind == "confirm_clear" then
        return ui.row({ key = "strip-clear", gap = ROW_GAP, align = "center" }, {
            ui.label({ text = "Delete every done todo in " .. current .. "?", flexGrow = 1 }),
            ui.button({ text = "Delete", variant = "destructive", onClick = "onClearDoneConfirm" }),
            ui.button({ text = "Cancel", variant = "ghost", onClick = "onStripCancel" }),
        })
    end
    if strip.kind == "delete_workspace" then
        local workspace = findWorkspace(strip.name)
        local contents = "its items"
        if workspace ~= nil then
            contents = (workspace.mute.muted and "its todos" or plural(workspace.open, "open todo")) .. " and " .. plural(workspace.notes, "note")
        end
        return ui.row({ key = "strip-delete-ws", gap = ROW_GAP, align = "center" }, {
            ui.label({ text = "Delete workspace " .. strip.name .. " with " .. contents .. "?", flexGrow = 1 }),
            ui.button({ text = "Delete", variant = "destructive", onClick = "onDeleteWorkspaceConfirm" }),
            ui.button({ text = "Cancel", variant = "ghost", onClick = "onStripCancel" }),
        })
    end
    return ui.row({ key = "strip-" .. strip.kind .. "-" .. (strip.name or ""), gap = ROW_GAP, align = "center" }, {
        ui.input({
            key = "strip-input-" .. strip.kind .. "-" .. (strip.name or ""),
            value = stripText,
            placeholder = strip.kind == "new_workspace" and "New workspace name" or "New name for " .. strip.name,
            focus = true,
            flexGrow = 1,
            onChange = function(value)
                stripText = value
            end,
            onSubmit = function(value)
                stripText = value
                onStripSubmit()
            end,
        }),
        glyphButton("strip-ok", "check", "Save (Enter)", "onStripSubmit", "primary"),
        glyphButton("strip-cancel", "x", "Cancel", "onStripCancel"),
    })
end

local function header()
    local children = {
        ui.label({ key = "title", text = "memo", fontSize = tokens.size.font.title, fontWeight = "bold" }),
        ui.label({ key = "version", text = pluginVersion, fontSize = 10, color = tokens.color.text.secondary }),
    }
    local workspace = current ~= nil and findWorkspace(current) or nil
    if workspace ~= nil and workspace.mute.muted and searchResults == nil then
        table.insert(children, ui.row({ key = "header-muted", gap = tokens.size.space.xs, align = "center", tooltip = "Right-click the workspace to unmute" }, {
            ui.glyph({ name = tokens.icon.item.muted, size = tokens.size.icon.sm, color = tokens.color.text.secondary }),
            ui.label({ text = workspace.mute.label, fontSize = tokens.size.font.caption, maxLines = 1, color = tokens.color.text.secondary }),
        }))
    end
    table.insert(children, ui.spacer({ key = "gap", flexGrow = 1 }))
    if view == "todos" and todoList ~= nil and searchResults == nil then
        table.insert(children, ui.button({
            key = "header-sort-" .. todoList.sort,
            glyph = tokens.icon.sort[todoList.sort],
            text = SORT_LABEL[todoList.sort],
            variant = "ghost",
            tooltip = "Sort order (S)",
            onClick = "onSortToggle",
        }))
    end
    table.insert(children, ui.button({
        key = "header-show-count-" .. tostring(showCount),
        glyph = "hash",
        variant = "ghost",
        selected = showCount,
        tooltip = showCount and "Hide the count on the bar" or "Show the count on the bar",
        onClick = "onShowCountToggle",
    }))
    table.insert(children, ui.button({
        key = "header-add",
        glyph = tokens.icon.item.add,
        variant = "primary",
        enabled = current ~= nil,
        tooltip = view == "notes" and "New note (N)" or "New todo (N)",
        onClick = "onAdd",
    }))
    table.insert(children, glyphButton("header-settings", "settings", "Plugin settings", "onOpenSettings"))
    table.insert(children, glyphButton("header-close", "x", "Close", "onClosePanel"))
    return ui.row({ key = "header", align = "center", gap = ROW_GAP }, children)
end

local function toolbar()
    return ui.row({ key = "toolbar", gap = ROW_GAP, align = "center" }, {
        ui.button({
            key = "tab-todos" .. (view == "todos" and "-on" or ""),
            glyph = tokens.icon.kind.todo,
            text = "Todos",
            variant = view == "todos" and "secondary" or "ghost",
            selected = view == "todos",
            onClick = function()
                setView("todos")
            end,
        }),
        ui.button({
            key = "tab-notes" .. (view == "notes" and "-on" or ""),
            glyph = tokens.icon.kind.note,
            text = "Notes",
            variant = view == "notes" and "secondary" or "ghost",
            selected = view == "notes",
            onClick = function()
                setView("notes")
            end,
        }),
        ui.input({
            key = "search-" .. searchFocusRev,
            value = query,
            placeholder = "Search every workspace (/)",
            focus = searchFocusRev > 0 and query == "",
            flexGrow = 1,
            onChange = function(value)
                query = value
                runSearch()
            end,
        }),
    })
end

render = function()
    if not panelOpen then
        return
    end
    if screen ~= nil then
        local parts
        if screen.kind == "picker" then
            parts = pickerView()
        elseif screen.kind == "todo" then
            parts = todoView()
        elseif screen.kind == "note" then
            parts = noteView()
        elseif screen.kind == "hours" then
            parts = activeHoursView()
        else
            parts = conflictView()
        end
        if errorText ~= nil then
            table.insert(parts, 2, ui.label({ key = "error", text = errorText, color = "error" }))
        end
        panel.render(ui.column({ key = "view-" .. screen.kind, flexGrow = 1, gap = 12, align = "stretch" }, parts))
        typesetFormulas()
        return
    end

    local parts = { header() }
    local stripNode = stripRow()
    if stripNode ~= nil then
        table.insert(parts, stripNode)
    end
    if errorText ~= nil then
        table.insert(parts, ui.row({ key = "error", gap = ROW_GAP, align = "center" }, {
            ui.label({ text = errorText, color = "error", flexGrow = 1 }),
            glyphButton("error-dismiss", "x", "Dismiss", "onErrorDismiss"),
        }))
    end
    table.insert(parts, workspaceTabs())
    table.insert(parts, toolbar())
    if searchResults ~= nil then
        table.insert(parts, searchBody())
    elseif current == nil then
        table.insert(parts, emptyBody("No workspaces yet.", ui.button({
            key = "first-workspace",
            glyph = "folder-plus",
            text = "Create a workspace",
            variant = "primary",
            onClick = function()
                strip = { kind = "new_workspace" }
                stripText = ""
                render()
            end,
        })))
    elseif view == "notes" then
        table.insert(parts, noteBody())
    else
        table.insert(parts, todoBody())
    end
    panel.render(ui.column({ key = "view-list", flexGrow = 1, gap = 12, align = "stretch" }, parts))
end

function onOpen(_context)
    panelOpen = true
    editingId = nil
    screen = nil
    strip = nil
    errorText = nil
    query = ""
    searchResults = nil
    ticks = 0
    panel.setWantsSecondTicks(true)
    noctalia.state.set("memo_open", true)
    render()
    reload()
end

function onClose()
    if editingId ~= nil then
        commitEdit()
    end
    panelOpen = false
    screen = nil
    strip = nil
    noctalia.state.set("memo_open", false)
end

function update()
    ticks += 1
    if ticks % REFRESH_TICKS == 0 then
        reload()
    end
end

noctalia.state.watch("memo_changed", function(event)
    if not panelOpen or type(event) ~= "table" then
        return
    end
    local affected = event.workspaces
    for _, name in ipairs(event.changed or {}) do
        if name == current or (screen ~= nil and name == screen.workspace) then
            affected = true
        end
    end
    if affected then
        reload()
    end
end)

function onAdd()
    addTodo()
end

function onSortToggle()
    if todoList ~= nil then
        act({ op = "set_sort", workspace = current, sort = NEXT_SORT[todoList.sort] })
    end
end

function onHideDoneToggle()
    hideDone = not hideDone
    persist()
    render()
end

function onShowCountToggle()
    showCount = not showCount
    persist()
    render()
end

function onShowLaterToggle()
    showLater = not showLater
    render()
end

function onKey(chord, pressed)
    if not pressed or editingId ~= nil or screen ~= nil or strip ~= nil then
        return
    end
    if chord == "n" then
        addTodo()
    elseif chord == "s" and view == "todos" then
        onSortToggle()
    elseif chord == "slash" then
        searchFocusRev += 1
        render()
    end
end

function onRowMenu(action, id)
    local row = findTodo(id)
    if row == nil then
        return
    end
    if action == "edit" then
        enterEdit(row)
    elseif action == "details" then
        openTodo(current, id)
    elseif action == "complete" then
        setDone(row, true)
    elseif action == "reopen" then
        setDone(row, false)
    elseif action == "due" then
        openPicker(row)
    elseif action == "conflict" then
        openConflicts("todo", id)
    elseif action == "delete" then
        deleteItem("todo", id)
    elseif action:sub(1, 5) == "prio-" then
        setPriority(row, action:sub(6))
    elseif action:sub(1, 5) == "move-" then
        moveToWorkspace("todo", id, action:sub(6))
    end
end

function onNoteMenu(action, id)
    local row = findNote(id)
    if row == nil then
        return
    end
    if action == "open" then
        openNote(current, id)
    elseif action == "edit" then
        cli.request({ op = "note", workspace = current, id = id }, function(reply)
            if reply.error ~= nil then
                fail(reply)
                return
            end
            screen = { kind = "note", workspace = reply.workspace, id = id, editing = true, draft = reply.body, note = reply }
            render()
        end)
    elseif action == "conflict" then
        openConflicts("note", id)
    elseif action == "delete" then
        deleteItem("note", id)
    elseif action:sub(1, 5) == "move-" then
        moveToWorkspace("note", id, action:sub(6))
    end
end

function onWorkspaceMenu(action, name)
    if action == "rename" then
        strip = { kind = "rename_workspace", name = name }
        stripText = name
    elseif action == "new" then
        strip = { kind = "new_workspace" }
        stripText = ""
    elseif action == "delete" then
        strip = { kind = "delete_workspace", name = name }
    elseif action == "unmute" then
        act({ op = "unmute", workspace = name })
    elseif action == "mute-custom" then
        openMutePicker(name)
    elseif action == "active-hours" then
        openActiveHours(name)
    elseif action:sub(1, 5) == "mute:" then
        act({ op = "mute", workspace = name, ["until"] = action:sub(6) })
    end
    render()
end

function onStripSubmit()
    local name = noctalia.string.trim(stripText)
    local kind, old = strip and strip.kind, strip and strip.name
    if name == "" or kind == nil then
        return
    end
    strip = nil
    if kind == "new_workspace" then
        act({ op = "create_workspace", name = name }, nil, function()
            selectWorkspace(name)
        end)
    elseif kind == "rename_workspace" and name ~= old then
        act({ op = "rename_workspace", name = old, new_name = name }, nil, function()
            if current == old then
                current = name
                persist()
            end
        end)
    else
        render()
    end
end

function onStripCancel()
    strip = nil
    render()
end

function onDeleteWorkspaceConfirm()
    local name = strip.name
    strip = nil
    act({ op = "delete_workspace", name = name, force = true })
end

function onClearDone()
    strip = { kind = "confirm_clear" }
    render()
end

function onClearDoneConfirm()
    strip = nil
    local requests = {}
    for _, row in ipairs(todoList ~= nil and todoList.done or {}) do
        table.insert(requests, { op = "delete", workspace = current, kind = "todo", id = row.id })
    end
    actAll(requests)
end

function onTodoDrop(payload, value)
    local gap = tonumber(value)
    if todoList == nil or gap == nil then
        return
    end
    local from = nil
    for index, row in ipairs(todoList.open) do
        if row.id == payload then
            from = index
        end
    end
    if from == nil or gap == from or gap == from + 1 then
        return
    end
    local position = from < gap and gap - 2 or gap - 1
    act({ op = "move_todo", workspace = current, id = payload, position = position })
end

function onPickerSave()
    local draft = screen.draft
    local id = screen.id
    if screen.showFrom then
        screen = screen.back
        act({ op = "set_show_from", workspace = current, id = id, show_from = calendar.format(draft) })
        return
    end
    if screen.mute then
        local value = calendar.format(draft)
        if value <= os.date(draft.allDay and "%Y-%m-%d" or "%Y-%m-%dT%H:%M") then
            screen.error = "That moment has already passed."
            render()
            return
        end
        local workspace = screen.workspace
        screen = screen.back
        act({ op = "mute", workspace = workspace, ["until"] = value })
        return
    end
    if calendar.isPast(draft) then
        screen.error = "That moment has already passed."
        render()
        return
    end
    screen = screen.back
    act({ op = "set_due", workspace = current, id = id, due = calendar.format(draft) })
end

function onMuteFor()
    local amount = tonumber(noctalia.string.trim(screen.amount))
    if amount == nil or amount ~= math.floor(amount) or amount < 1 or amount > 9999 then
        screen.error = "Enter a whole number from 1 to 9999."
        render()
        return
    end
    local workspace = screen.workspace
    local value = string.format("%d%s", amount, DURATION_SUFFIX[screen.unit + 1])
    screen = screen.back
    act({ op = "mute", workspace = workspace, ["until"] = value })
end

function onActiveHoursSave()
    local days = {}
    for _, day in ipairs(DAYS) do
        if screen.days[day] then
            table.insert(days, day)
        end
    end
    if #days == 0 then
        screen.error = "Pick at least one day."
        render()
        return
    end
    local start, finish = screen.start, screen.finish
    if not screen.allDay and start.hour == finish.hour and start.minute == finish.minute then
        screen.error = "Start and end must differ."
        render()
        return
    end
    local request = { op = "set_mute_schedule", workspace = screen.workspace }
    local nullKeys = {}
    if #days == #DAYS then
        table.insert(nullKeys, "days")
    else
        request.days = days
    end
    if screen.allDay then
        table.insert(nullKeys, "hours")
    else
        request.hours = string.format("%02d:%02d-%02d:%02d", start.hour, start.minute, finish.hour, finish.minute)
    end
    screen = screen.back
    act(request, nullKeys)
end

function onActiveHoursRemove()
    local workspace = screen.workspace
    screen = screen.back
    act({ op = "set_mute_schedule", workspace = workspace }, { "days", "hours" })
end

function onPickerClear()
    local id = screen.id
    local showFrom = screen.showFrom
    screen = screen.back
    if showFrom then
        act({ op = "set_show_from", workspace = current, id = id }, { "show_from" })
    else
        act({ op = "set_due", workspace = current, id = id }, { "due" })
    end
end

function onTodoSave()
    local text = noctalia.string.trim(screen.text)
    if text == "" then
        errorText = "A todo needs text."
        render()
        return
    end
    local workspace, id, details = screen.workspace, screen.id, screen.details
    screen.text = text
    act({ op = "edit_todo", workspace = workspace, id = id, text = text, details = details }, nil, function()
        if screen ~= nil and screen.kind == "todo" and screen.id == id then
            screen.editingDetails = false
        end
    end)
end

function onTodoRevert()
    screen.text = screen.detail.text
    screen.details = screen.detail.details
    screen.editingDetails = false
    screen.rev += 1
    render()
end

function onNoteSave()
    local body = screen.draft
    local workspace, id = screen.workspace, screen.id
    if id == nil then
        if isBlank(body) then
            closeScreen()
            return
        end
        act({ op = "add_note", workspace = workspace, body = body }, nil, function(reply)
            screen = { kind = "note", workspace = workspace, id = reply.id, editing = false, note = reply }
        end)
        return
    end
    act({ op = "edit_note", workspace = workspace, id = id, body = body }, nil, function(reply)
        screen = { kind = "note", workspace = workspace, id = id, editing = false, note = reply }
    end)
end

function onNoteCancel()
    if screen.id == nil then
        closeScreen()
        return
    end
    screen.editing = false
    render()
    loadScreen()
end

function onErrorDismiss()
    errorText = nil
    render()
end

function onOpenSettings()
    noctalia.openSettings()
end

function onClosePanel()
    panel.close()
end

noctalia.sound.load(COMPLETE_SOUND, "sounds/task-complete.wav", function(ok)
    soundReady = ok == true
end)
