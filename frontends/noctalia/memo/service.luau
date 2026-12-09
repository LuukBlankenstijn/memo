--!nonstrict
local cli = require("./lib/cli.luau")

local REFRESH_MS = 30000
local OVERDUE_SOUND = "memo-overdue"

local revision = 0
local watching = false
local lastOverdue = nil
local soundReady = false

local function publishSummary(reply)
    if reply.error ~= nil then
        noctalia.state.set("memo_summary", { error = reply.error.message, workspaces = {}, open = 0, overdue = 0, due_today = 0 })
        return
    end
    local open, overdue, dueToday = 0, 0, 0
    for _, workspace in ipairs(reply.workspaces) do
        open += workspace.open
        overdue += workspace.overdue
        dueToday += workspace.due_today
    end
    if lastOverdue ~= nil and overdue > lastOverdue and soundReady and noctalia.getConfig("sound_on_overdue") then
        noctalia.sound.play(OVERDUE_SOUND)
    end
    lastOverdue = overdue
    noctalia.state.set("memo_summary", { workspaces = reply.workspaces, open = open, overdue = overdue, due_today = dueToday })
end

local function refresh()
    cli.request({ op = "workspaces" }, publishSummary)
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
    revision += 1
    noctalia.state.set("memo_changed", { revision = revision, workspaces = event.workspaces == true, changed = event.changed or {} })
    refresh()
end

function update()
    if not watching then
        watching = noctalia.runStream(cli.watchCommand(), onWatchLine)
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
