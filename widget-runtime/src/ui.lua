local function row(items) return {"row", items} end
local function column(rows)
    local result = {}
    for i, line in ipairs(rows) do
        if i > 6 then error("Too many rows") end
        if (line[3] and line[1] ~= "sparkline" and line[1] ~= "progress" and line[1] ~= "bars")
            or line[1] == "icon" or line[1] == "weather" or line[1] == "spacer" then
            line = row {line}
        end
        result[i] = line
    end
    return result
end
return {
    card = column, column = column, row = row,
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
