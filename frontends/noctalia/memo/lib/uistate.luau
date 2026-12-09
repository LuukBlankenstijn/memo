--!nonstrict
local uistate = {}

local DEFAULTS = { workspace = nil, view = "todos", hideDone = false, showCount = true }

local function path()
    local base = noctalia.getenv("XDG_STATE_HOME")
    if base == nil or base == "" then
        base = noctalia.expandPath("~/.local/state")
    end
    return base .. "/memo", base .. "/memo/noctalia.json"
end

function uistate.load()
    local _, file = path()
    local decoded = noctalia.json.decode(noctalia.readFile(file) or "")
    local state = table.clone(DEFAULTS)
    if type(decoded) == "table" then
        for key in DEFAULTS do
            if decoded[key] ~= nil then
                state[key] = decoded[key]
            end
        end
        if type(decoded.workspace) == "string" then
            state.workspace = decoded.workspace
        end
    end
    return state
end

function uistate.save(state)
    local dir, file = path()
    noctalia.mkdirAll(dir)
    return noctalia.writeFile(file, noctalia.json.encode(state))
end

return uistate
