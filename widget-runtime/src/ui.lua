local function row(items) return {"row", items} end
local function normalize(line)
    local kind = line[1]
    if type(kind) == "table" then return {"column", line} end
    if (line[3] and kind ~= "sparkline" and kind ~= "curve" and kind ~= "progress" and kind ~= "bars" and kind ~= "item" and kind ~= "tile")
        or kind == "icon" or kind == "weather" or kind == "spacer"
        or kind == "badge" or kind == "image" then return row {line} end
    return line
end
local function column(rows, grid)
    -- Preserve every key of a history card: ipairs would hide extra rows after a gap.
    if type(rows[1]) == "table" and rows[1][1] == "history" then return rows end
    local result = {state=rows.state}
    for i, line in ipairs(rows) do
        if i > (grid and 7 or 6) then error("Too many rows") end
        result[i] = normalize(line)
    end
    return result
end
-- Lines beside the others, such as a large picture. They are centered unless they say where
-- they go.
local function side(options)
    if type(options[1]) == "string" then options = {options} end
    local lines = column(options)
    for _, line in ipairs(lines) do
        local place = line[1] == "row" and line[2]
        if place and place.center == nil and place.top == nil then place.center = true end
    end
    return {"side", lines, width=options.width}
end
local function card(rows)
    local result = column(rows)
    if rows.side then table.insert(result, 1, side(rows.side)) end
    return result
end
return {
    card = card, column = column, row = row,
    item = function(label, options) return {"item", tostring(label), options} end,
    tile = function(label, options) return {"tile", tostring(label), options} end,
    grid = function(items) return {"grid", column(items, true), columns=items.columns, gap=items.gap} end,
    stack = function(items) return {"stack", column(items)} end,
    divider = function(options) return {"divider", options or {}} end,
    badge = function(value, options) return {"badge", tostring(value), options} end,
    band = function(options) return {"band", "band", options} end,
    history = function(options) return {"history", options} end,
    image = function(name, options) return {"image", name, options} end,
    lineChart = function(values, options) return {"sparkline", values, options} end,
    curveChart = function(values, options) return {"curve", values, options} end,
    spacer = function(width) return {"spacer", width} end,
    icon = function(name, options) return {"icon", name, options} end,
    weatherIcon = function(name, options) return {"weather", name, options} end,
    sparkline = function(values, options) return {"sparkline", values, options} end,
    text = function(value, options)
        local kind = options and options.style or "text"
        if options and (next(options) ~= "style" or next(options, "style")) then
            return {kind, tostring(value), options}
        end
        return {kind, tostring(value)}
    end,
    number = function(value, options) return {"headline", tostring(value), options} end,
    progress = function(value, options) return {"progress", value, options} end,
    bars = function(values, options) return {"bars", values, options} end
}
