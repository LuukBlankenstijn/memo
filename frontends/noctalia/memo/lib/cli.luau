--!nonstrict
local cli = {}

local function baseArgv()
    local command = noctalia.getConfig("memo_command")
    local argv = { (command ~= nil and command ~= "") and command or "memo" }
    local data = noctalia.getConfig("data_folder")
    if data ~= nil and data ~= "" then
        table.insert(argv, "--data")
        table.insert(argv, noctalia.expandPath(data))
    end
    return argv
end

local function quote(word)
    return "'" .. (word:gsub("'", "'\\''")) .. "'"
end

local function failure(message)
    return { error = { code = "cli", message = message } }
end

function cli.encode(request, nullKeys)
    local encoded = noctalia.json.encode(request)
    for _, key in ipairs(nullKeys or {}) do
        encoded = encoded:sub(1, -2) .. ',"' .. key .. '":null}'
    end
    return encoded
end

function cli.request(request, onReply, nullKeys)
    local argv = baseArgv()
    table.insert(argv, "json")
    table.insert(argv, cli.encode(request, nullKeys))
    local started = noctalia.runAsync(argv, function(result)
        local reply = noctalia.json.decode(result.stdout or "")
        if type(reply) ~= "table" then
            local stderr = noctalia.string.trim(result.stderr or "")
            reply = failure(stderr ~= "" and stderr or "memo exited without a reply")
        end
        onReply(reply)
    end)
    if not started then
        onReply(failure("could not start " .. argv[1]))
    end
end

function cli.sequence(requests, onDone)
    local index = 0
    local function step(reply)
        if reply ~= nil and reply.error ~= nil then
            onDone(reply)
            return
        end
        index += 1
        if index > #requests then
            onDone(reply or {})
            return
        end
        cli.request(requests[index], step)
    end
    step(nil)
end

function cli.formulas(latex, size, scale, color, onReply)
    local argv = baseArgv()
    for _, word in ipairs({ "formulas", "--size", tostring(size), "--scale", tostring(scale), "--color", color, "--" }) do
        table.insert(argv, word)
    end
    for _, source in ipairs(latex) do
        table.insert(argv, source)
    end
    local started = noctalia.runAsync(argv, function(result)
        local reply = noctalia.json.decode(result.stdout or "")
        onReply(type(reply) == "table" and reply or {})
    end)
    if not started then
        onReply({})
    end
end

function cli.watchCommand()
    local words = {}
    for _, word in ipairs(baseArgv()) do
        table.insert(words, quote(word))
    end
    return table.concat(words, " ") .. " watch; echo '{\"stopped\":true}'"
end

return cli
