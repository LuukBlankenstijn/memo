--!nonstrict
local cli = require("./lib/cli.luau")
local calendar = require("./lib/calendar.luau")

local REFRESH_MS = 30000
local MIN_REFRESH_MS = 1000
local CHANGE_MARGIN_MS = 1000
local OVERDUE_SOUND = "memo-overdue"

local revision = 0
local watching = false
local lastOverdue = nil
local soundReady = false
local nextChange = nil
local intervalMs = REFRESH_MS

local function scheduleNextChange(moment)
    nextChange = moment
    local want = REFRESH_MS
    if moment ~= nil then
        want = math.clamp(calendar.secondsUntil(moment) * 1000 + CHANGE_MARGIN_MS, MIN_REFRESH_MS, REFRESH_MS)
    end
    if want ~= intervalMs then
        intervalMs = want
        noctalia.setUpdateInterval(want)
    end
end

local function publishSummary(reply)
    if reply.error ~= nil then
        scheduleNextChange(nil)
        noctalia.state.set("memo_summary", { error = reply.error.message, workspaces = {}, open = 0, overdue = 0, due_today = 0 })
        return
    end
    scheduleNextChange(reply.next_change)
    local open, overdue, dueToday = 0, 0, 0
    local unmutedOverdue, rose = {}, false
    for _, workspace in ipairs(reply.workspaces) do
        open += workspace.open
        overdue += workspace.overdue
        dueToday += workspace.due_today
        if not workspace.mute.muted then
            unmutedOverdue[workspace.name] = workspace.overdue
            local before = lastOverdue ~= nil and lastOverdue[workspace.name] or nil
            if before ~= nil and workspace.overdue > before then
                rose = true
            end
        end
    end
    if rose and soundReady and noctalia.getConfig("sound_on_overdue") then
        noctalia.sound.play(OVERDUE_SOUND)
    end
    lastOverdue = unmutedOverdue
    noctalia.state.set("memo_summary", { workspaces = reply.workspaces, open = open, overdue = overdue, due_today = dueToday })
end

local function refresh()
    cli.request({ op = "workspaces" }, publishSummary)
end

local function announce(workspaces, changed)
    revision += 1
    noctalia.state.set("memo_changed", { revision = revision, workspaces = workspaces, changed = changed })
    refresh()
end

local function onWatchLine(line)
    local event = noctalia.json.decode(line)
    if type(event) ~= "table" or event.error ~= nil then
        return
    end
    if event.stopped then
        watching = false
        return
    end
    announce(event.workspaces == true, event.changed or {})
end

function update()
    if not watching then
        watching = noctalia.runStream(cli.watchCommand(), onWatchLine)
    end
    if nextChange ~= nil and os.date("%Y-%m-%dT%H:%M") >= nextChange then
        nextChange = nil
        announce(true, {})
        return
    end
    refresh()
end

function onResume()
    refresh()
end

noctalia.sound.load(OVERDUE_SOUND, "sounds/task-complete.wav", function(ok)
    soundReady = ok == true
end)
noctalia.setUpdateInterval(REFRESH_MS)
update()
