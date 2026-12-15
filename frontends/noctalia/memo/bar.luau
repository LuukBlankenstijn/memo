--!nonstrict
local uistate = require("./lib/uistate.luau")

local TICK_MS, BLINK_TICK_MS = 2000, 1000

local open = false
local summary = noctalia.state.get("memo_summary")
local showCount = noctalia.state.get("memo_show_count")
local blinkOn = false
local tickMs = TICK_MS

if showCount == nil then
    showCount = uistate.load().showCount
end

local function plural(count, word)
    return count .. " " .. word .. (count == 1 and "" or "s")
end

local function countText()
    local mode = noctalia.getConfig("count_mode") or "open"
    local due = summary.overdue + summary.due_today
    if mode == "due" then
        return due .. " due"
    elseif mode == "both" then
        return due .. "/" .. summary.open
    end
    return plural(summary.open, "todo")
end

local function tooltip()
    local rows = {}
    for _, workspace in ipairs(summary.workspaces) do
        local value = plural(workspace.open, "todo")
        if workspace.mute.muted then
            value = workspace.mute.label
        elseif workspace.overdue > 0 then
            value ..= " · " .. workspace.overdue .. " overdue"
        end
        table.insert(rows, { key = workspace.name, value = value })
    end
    if #rows == 0 then
        return "No workspaces yet"
    end
    return rows
end

local function render()
    if summary == nil then
        barWidget.setGlyph(noctalia.getConfig("glyph"))
        barWidget.setGlyphColor("on_surface")
        barWidget.setText("")
        barWidget.setTooltip("Loading memo…")
        return
    end
    if summary.error ~= nil then
        barWidget.setGlyph("alert-triangle")
        barWidget.setGlyphColor("error")
        barWidget.setText("")
        barWidget.setTooltip(summary.error)
        return
    end
    if summary.overdue > 0 then
        barWidget.setGlyph("alarm")
        barWidget.setGlyphColor(blinkOn and "error" or "on_surface")
        barWidget.setText(summary.overdue .. " overdue")
        barWidget.setTooltip(tooltip())
        return
    end
    barWidget.setGlyph(noctalia.getConfig("glyph"))
    barWidget.setGlyphColor(open and "primary" or "on_surface")
    if noctalia.getConfig("show_label") == false then
        barWidget.setText("")
    else
        local label = noctalia.getConfig("label") or "memo"
        if showCount then
            local count = countText()
            label = label ~= "" and label .. " · " .. count or count
        end
        barWidget.setText(label)
    end
    barWidget.setTooltip(tooltip())
end

local function retick()
    local want = (summary ~= nil and summary.overdue ~= nil and summary.overdue > 0) and BLINK_TICK_MS or TICK_MS
    if want ~= tickMs then
        tickMs = want
        noctalia.setUpdateInterval(want)
    end
end

noctalia.state.watch("memo_open", function(value)
    open = value == true
    render()
end)

noctalia.state.watch("memo_summary", function(value)
    summary = value
    retick()
    render()
end)

noctalia.state.watch("memo_show_count", function(value)
    showCount = value ~= false
    render()
end)

function update()
    blinkOn = summary ~= nil and summary.overdue ~= nil and summary.overdue > 0 and not blinkOn
    render()
end

noctalia.setUpdateInterval(TICK_MS)
render()
