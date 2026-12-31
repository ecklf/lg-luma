local function row(items) return {"row", items} end
local function normalize(line)
    local kind = line[1]
    if type(kind) == "table" then return {"column", line} end
    if (line[3] and kind ~= "sparkline" and kind ~= "curve" and kind ~= "progress" and kind ~= "bars")
        or kind == "icon" or kind == "weather" or kind == "spacer" or kind == "badge" then return row {line} end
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
return {
    -- What scripts for several versions of Luma can ask for before they use it.
    supports = {button_image = true},
    -- A card inside a layout is a column, so both take the same options.
    card = column, row = row,
    column = function(rows)
        local result = column(rows)
        if rows.gap then return {"column", result, gap=rows.gap} end
        return result
    end,
    button = function(options) return {"button", options} end,
    -- Deprecated: what buttons were called up to 3.28. Installed widgets still use it.
    item = function(label, options)
        options = options or {}
        return {"button", {
            label = tostring(label), id = options.id, detail = options.detail, action = options.action
        }}
    end,
    grid = function(items)
        return {"grid", column(items, true), columns=items.columns, widths=items.widths, gap=items.gap}
    end,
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
