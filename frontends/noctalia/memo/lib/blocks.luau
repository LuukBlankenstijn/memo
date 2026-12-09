--!nonstrict
local blocks = {}

local MARKER_W = 32
local GAP = 6

local function escape(text)
    return (text:gsub("([\\`*_~%[%]#<>|])", "\\%1"))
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
            local fence = node.text:find("`", 1, true) and "``" or "`"
            table.insert(parts, fence .. node.text .. fence)
        elseif node.type == "link" then
            table.insert(parts, "[" .. inline(node.content) .. "](" .. node.url .. ")")
        elseif node.type == "break" then
            table.insert(parts, "  \n")
        end
    end
    return table.concat(parts)
end

local render

local function listItem(list, position, item, width, onCheck)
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
        ui.column({ gap = GAP }, render(item.blocks, width - MARKER_W - GAP, onCheck)),
    })
end

render = function(list, width, onCheck)
    local nodes = {}
    for _, block in ipairs(list or {}) do
        if block.type == "heading" then
            table.insert(nodes, ui.markdown({ text = string.rep("#", block.level) .. " " .. inline(block.content), width = width }))
        elseif block.type == "paragraph" then
            table.insert(nodes, ui.markdown({ text = inline(block.content), width = width }))
        elseif block.type == "code" then
            table.insert(nodes, ui.markdown({ text = "```" .. (block.lang or "") .. "\n" .. block.text .. "\n```", width = width }))
        elseif block.type == "quote" then
            table.insert(nodes, ui.row({ gap = 10 }, {
                ui.box({ width = 3, fill = "outline_variant", radius = 2 }),
                ui.column({ gap = GAP }, render(block.blocks, width - 13, onCheck)),
            }))
        elseif block.type == "rule" then
            table.insert(nodes, ui.separator({}))
        elseif block.type == "list" then
            local items = {}
            for position, item in ipairs(block.items) do
                table.insert(items, listItem(block, position, item, width, onCheck))
            end
            table.insert(nodes, ui.column({ gap = 2 }, items))
        end
    end
    return nodes
end

blocks.render = render

return blocks
