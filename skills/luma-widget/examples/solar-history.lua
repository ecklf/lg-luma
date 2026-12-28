-- Connect SOLARMAN Smart privately on the TV. Never enter credentials here.
-- The paired preview and disconnected widget use labeled demo data.
-- Price is in major currency units per kWh (0.28 EUR = 28 cents). Set 0 to hide.
-- The runtime tests use solar-history.json as a fixture and {} for an empty plant.
-- The sample values assume W and kWh.
local function days(year, month)
    if month == 2 and year % 4 == 0 and (year % 100 ~= 0 or year % 400 == 0) then return 29 end
    return ({31,28,31,30,31,30,31,31,30,31,30,31})[month]
end

-- Model the plant history endpoint's 30-day limit. A completed 31-day
-- month needs a second reply. Derive every page from the same daily series.
local function demo(now)
    local result = {asOf=now, realTime={success=true, generationPower=482}, history={}}
    local season = {88, 135, 248, 320, 388, 412, 428, 368, 286, 197, 119, 77}
    for year = now.year - 2, now.year do
        for month = 1, year == now.year and now.month or 12 do
            local count = year == now.year and month == now.month and now.day or days(year, month)
            for start = 1, count, 30 do
                local items = {}
                for day = start, math.min(count, start + 29) do
                    local sunlight = 0.15 + 0.85 * ((year * 31 + month * 17 + day * day * 7 + day * 19) % 101) / 100
                    table.insert(items, {year=year, month=month, day=day,
                        generationValue=math.floor(season[month] * sunlight + 0.5) / 100})
                end
                table.insert(result.history, {success=true, stationDataItems=items})
            end
        end
    end
    return result
end

return {
    name = "Solar", provider = "solarman", sizes = {{3, 2}, {2, 2}, {4, 2}}, refresh = 300,
    settings = {
        {key="pricePerKwh", type="number", label="Price per kWh (0 = off)",
            default=0.28, min=0, max=1000000},
        {key="currency", type="select", label="Currency", default="EUR",
            options={"EUR", "USD", "GBP", "CHF", "CAD", "AUD", "JPY", "CNY",
                "BRL", "PLN", "CZK", "SEK", "HUF", "TRY", "ILS", "UAH"}},
        {key="barColor", type="color", label="Chart color", default="#FFFFFF"},
        {key="chartStyle", type="select", label="Chart style", default="Bars", options={"Bars", "Curve"}}
    },
    render = function(ctx)
        local data = ctx.data
        if not ctx.status.data and type(data) ~= "table" then data = demo(ctx.time) end
        assert(type(data) == "table")
        local title = ctx.status.solarman and "Solar" or "Solar · Demo"
        if ctx.status.solarman and data.message then return ui.card {ui.text(title), ui.text(data.message)} end
        if not next(data) then return ui.card {ui.text(title), ui.text("No readings yet")} end
        local now = data.asOf
        assert(now.month >= 1 and now.month <= 12 and now.day >= 1 and now.day <= days(now.year, now.month))
        local months = {}
        for year = now.year - 2, now.year do
            for month = 1, year == now.year and now.month or 12 do
                local count = year == now.year and month == now.month and now.day or days(year, month)
                local values = {}
                for i = 1, count do values[i] = false end
                table.insert(months, {year=year, month=month, days=values})
            end
        end
        local found = false
        -- Monthly generation is an independent reading, not another daily sample.
        for _, item in ipairs(data.monthly or {}) do
            local month = months[(item.year - now.year + 2) * 12 + item.month]
            assert(month and month.month == item.month and month.total == nil)
            if type(item.generationValue) == "number" then
                month.total = item.generationValue
                found = true
            end
        end
        for _, page in ipairs(data.history) do
            assert(page.success == true and #page.stationDataItems <= 30)
            for _, item in ipairs(page.stationDataItems) do
                local month = months[(item.year - now.year + 2) * 12 + item.month]
                assert(month and month.month == item.month and month.days[item.day] ~= nil)
                if type(item.generationValue) == "number" then
                    month.days[item.day] = item.generationValue
                    found = true
                end
            end
        end
        local power = data.realTime and data.realTime.success and data.realTime.generationPower
        local current = type(power) == "number" and power >= 0 and string.format("%.0f W", power) or "–"
        if not found and current == "–" then return ui.card {ui.text(title), ui.text("No readings yet")} end
        local rate = ctx.settings.pricePerKwh
        return ui.card {ui.history {
            title=title, current=current, unit="kWh", color=ctx.settings.barColor, months=months,
            style=string.lower(ctx.settings.chartStyle),
            price=rate > 0 and {rate=rate, currency=ctx.settings.currency} or nil
        }}
    end
}
