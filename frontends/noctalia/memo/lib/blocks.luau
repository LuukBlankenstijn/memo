--!nonstrict
local blocks = {}

local MARKER_W = 32
local GAP = 6
local BODY_SIZE = 14
local CHAR_W = 0.62 * BODY_SIZE

blocks.FORMULA_SIZE = BODY_SIZE * 1.2

local function escape(text)
    return (text:gsub("([\\`*_~%[%]#<>|$])", "\\%1"))
end

local function codeSpan(text)
    local fence = text:find("`", 1, true) and "``" or "`"
    return fence .. text .. fence
end

local function inline(nodes)
    local parts = {}
    for _, node in ipairs(nodes or {}) do
        if node.type == "text" then
            table.insert(parts, escape(node.text))
        elseif node.type == "emphasis" then
            table.insert(parts, "*" .. inline(node.content) .. "*")
        elseif node.type == "strong" then
            table.insert(parts, "**" .. inline(node.content) .. "**")
        elseif node.type == "strikethrough" then
            table.insert(parts, "~~" .. inline(node.content) .. "~~")
        elseif node.type == "code" then
            table.insert(parts, codeSpan(node.text))
        elseif node.type == "math" then
            table.insert(parts, codeSpan("$" .. node.text .. "$"))
        elseif node.type == "link" then
            table.insert(parts, "[" .. inline(node.content) .. "](" .. node.url .. ")")
        elseif node.type == "break" then
            table.insert(parts, "  \n")
        end
    end
    return table.concat(parts)
end

local function hasMath(nodes)
    for _, node in ipairs(nodes or {}) do
        if node.type == "math" or (node.content ~= nil and hasMath(node.content)) then
            return true
        end
    end
    return false
end

local function flatten(nodes, style, out)
    for _, node in ipairs(nodes or {}) do
        if node.type == "text" then
            table.insert(out, { text = node.text, style = style })
        elseif node.type == "code" then
            table.insert(out, { text = node.text, style = { code = true, link = style.link } })
        elseif node.type == "math" or node.type == "break" then
            table.insert(out, node)
        else
            local inner = table.clone(style)
            inner[node.type] = true
            flatten(node.content, inner, out)
        end
    end
    return out
end

local function sameStyle(a, b)
    return a.strong == b.strong and a.code == b.code and a.link == b.link
end

local function label(run)
    return ui.label({
        text = run.text,
        fontSize = BODY_SIZE,
        fontWeight = run.style.strong and "bold" or nil,
        fontFamily = run.style.code and "monospace" or nil,
        color = run.style.link and "primary" or nil,
    })
end

local function mathParagraph(nodes, width, formula)
    local lines, line, used, run = {}, {}, 0, nil
    local function finishLine()
        table.insert(lines, ui.row({ gap = 0, align = "center" }, line))
        line, used = {}, 0
    end
    local function place(node, nodeWidth)
        if used > 0 and used + nodeWidth > width then
            finishLine()
        end
        table.insert(line, node)
        used += nodeWidth
    end
    for _, piece in ipairs(flatten(nodes, {}, {})) do
        if piece.type == "break" then
            run = nil
            finishLine()
        elseif piece.type == "math" then
            run = nil
            local entry = formula(piece.text)
            if entry ~= nil then
                place(ui.image({ path = entry.path, width = entry.width, height = entry.height }), entry.width)
            else
                local text = "$" .. piece.text .. "$"
                place(label({ text = text, style = { code = true } }), #text * CHAR_W)
            end
        else
            for word, space in piece.text:gmatch("(%S*)(%s*)") do
                local text = word .. space
                if text ~= "" then
                    local wordWidth = utf8.len(text) * CHAR_W
                    if run ~= nil and sameStyle(run.style, piece.style) and used + wordWidth <= width then
                        run.text ..= text
                        line[#line] = label(run)
                        used += wordWidth
                    else
                        run = { text = text, style = piece.style }
                        place(label(run), wordWidth)
                    end
                end
            end
        end
    end
    if #line > 0 then
        finishLine()
    end
    return ui.column({ gap = 2 }, lines)
end

local render

local function listItem(list, position, item, width, onCheck, formula)
    local marker
    if item.check ~= nil then
        local check = item.check
        marker = ui.button({
            glyph = check.checked and "square-check" or "square",
            variant = "ghost",
            width = MARKER_W,
            onClick = function()
                onCheck(check.index, not check.checked)
            end,
        })
    else
        marker = ui.label({
            text = list.ordered and ((list.start or 1) + position - 1) .. "." or "•",
            width = MARKER_W,
            textAlign = "end",
            color = "on_surface_variant",
        })
    end
    return ui.row({ gap = GAP, align = item.check ~= nil and "center" or "start" }, {
        marker,
        ui.column({ gap = GAP }, render(item.blocks, width - MARKER_W - GAP, onCheck, formula)),
    })
end

render = function(list, width, onCheck, formula)
    local nodes = {}
    for _, block in ipairs(list or {}) do
        if block.type == "heading" then
            table.insert(nodes, ui.markdown({ text = string.rep("#", block.level) .. " " .. inline(block.content), width = width }))
        elseif block.type == "paragraph" and hasMath(block.content) then
            table.insert(nodes, mathParagraph(block.content, width, formula))
        elseif block.type == "paragraph" then
            table.insert(nodes, ui.markdown({ text = inline(block.content), width = width }))
        elseif block.type == "math" then
            local entry = formula(block.text)
            if entry ~= nil then
                table.insert(nodes, ui.row({ justify = "center" }, {
                    ui.image({ path = entry.path, width = entry.width, height = entry.height }),
                }))
            else
                table.insert(nodes, ui.markdown({ text = "```\n$$" .. block.text .. "$$\n```", width = width }))
            end
        elseif block.type == "code" then
            table.insert(nodes, ui.markdown({ text = "```" .. (block.lang or "") .. "\n" .. block.text .. "\n```", width = width }))
        elseif block.type == "quote" then
            table.insert(nodes, ui.row({ gap = 10 }, {
                ui.box({ width = 3, fill = "outline_variant", radius = 2 }),
                ui.column({ gap = GAP }, render(block.blocks, width - 13, onCheck, formula)),
            }))
        elseif block.type == "rule" then
            table.insert(nodes, ui.separator({}))
        elseif block.type == "list" then
            local items = {}
            for position, item in ipairs(block.items) do
                table.insert(items, listItem(block, position, item, width, onCheck, formula))
            end
            table.insert(nodes, ui.column({ gap = 2 }, items))
        end
    end
    return nodes
end

blocks.render = render

return blocks
