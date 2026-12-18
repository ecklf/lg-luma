return {
    card = function(rows) return rows end,
    text = function(value, options)
        return {options and options.style or "text", tostring(value)}
    end,
    number = function(value) return {"headline", tostring(value)} end,
    progress = function(value) return {"progress", value} end,
    bars = function(values) return {"bars", values} end
}
