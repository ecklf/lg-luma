-- Preview with visitors.json. Live feed: {"visitors":1234} plus optional
-- oldest-first history. Without a series, keep one observation per day.
return {
    name = "Visitors", size = {2, 1}, refresh = 3600,
    render = function(ctx)
        local total = ctx.data.visitors
        assert(type(total) == "number" and total >= 0)
        local today = ctx.format.isoDate()
        local values = {}
        local series = ctx.data.history or ctx.state.values or {}
        local last = #series
        if not ctx.data.history and ctx.state.day == today then last = last - 1 end
        local limit = ctx.data.history and 30 or 29
        for i = math.max(1, last - limit + 1), last do
            assert(type(series[i]) == "number" and series[i] >= 0)
            table.insert(values, series[i])
        end
        if not ctx.data.history or #values == 0 then table.insert(values, total) end
        local peak = 1
        for _, n in ipairs(values) do peak = math.max(peak, n) end
        local bars = {}
        for _, n in ipairs(values) do table.insert(bars, n / peak) end
        return ui.card {
            state={day=today, values=values},
            ui.button {
                label = "Visitors", value = tostring(total),
                detail = "Up to 30 days · today may be incomplete"
            },
            ui.bars(bars)
        }
    end
}
