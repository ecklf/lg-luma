-- Solar production from SOLARMAN Smart. Sign in on the TV under Connection, never here.
-- Until then, and in the paired preview, the card shows labeled demo data.
-- Price is in major currency units per kWh (0.28 EUR = 28 cents). Set 0 to hide.
-- solar-history.json is a test fixture for December 2026. Leave the sample empty for the demo.
local function days(year, month)
    if month == 2 and year % 4 == 0 and (year % 100 ~= 0 or year % 400 == 0) then return 29 end
    return ({31,28,31,30,31,30,31,31,30,31,30,31})[month]
end

local function post(path, body, refresh)
    body.stationId, body.userId = "{account}", "{user}"
    return {method="POST", path="/station/v1.0/" .. path, query={language="en"}, body=body, refresh=refresh}
end

local function history(kind, from, to, refresh)
    return post("history", {timeType=kind, startTime=from, endTime=to}, refresh)
end

-- The API returns at most 30 days per request, so a long month needs two. Only the page
-- with today changes during the day. Past months are kept until Luma restarts.
local function daily(result, now, year, month)
    local current = year == now.year and month == now.month
    local count = current and now.day or days(year, month)
    for first = 1, count, 30 do
        local last = math.min(count, first + 29)
        local date = string.format("%04d-%02d-", year, month) .. "%02d"
        local refresh = not current and 2592000 or last == count and 300 or 86400
        result[string.format("d%04d%02d_%d", year, month, first)] =
            history(2, string.format(date, first), string.format(date, last), refresh)
    end
end

local function yearly(result, now, year)
    local current = year == now.year
    result["y" .. year] = history(3, year .. "-01",
        string.format("%04d-%02d", year, current and now.month or 12), current and 86400 or 2592000)
end

local function demo(now)
    local items = {}
    local season = {88, 135, 248, 320, 388, 412, 428, 368, 286, 197, 119, 77}
    for year = now.year - 2, now.year do
        for month = 1, year == now.year and now.month or 12 do
            local count = year == now.year and month == now.month and now.day or days(year, month)
            for day = 1, count do
                local sunlight = 0.15 + 0.85 * ((year * 31 + month * 17 + day * day * 7 + day * 19) % 101) / 100
                table.insert(items, {year=year, month=month, day=day,
                    generationValue=math.floor(season[month] * sunlight + 0.5) / 100})
            end
        end
    end
    return {power={generationPower=482, lastUpdateTime=0}, demo={stationDataItems=items}}
end

local function reading(value)
    return type(value) == "number" and value >= 0 and value <= 1e9 and value or false
end

return {
    sdk = 2, name = "Solar", sizes = {{3, 2}, {2, 2}, {4, 2}}, refresh = 300,
    connection = {
        server = "https://globalapi.solarmanpv.com", token = {authorization="bearer"}, demo = true,
        login = {
            fields = {
                {key="email", type="email"}, {key="password", type="password"},
                {key="app_id", label="App ID"}, {key="app_secret", type="password", label="App Secret"}
            },
            request = {
                path = "/account/v1.0/token", query = {appId="{app_id}", language="en"},
                body = {email="{email}", password="{password:sha256}", appSecret="{app_secret}"}
            },
            token = "access_token", expires = "expires_in", keep = {user="uid"},
            accounts = {
                request = {method="POST", path="/station/v1.0/list", query={language="en"},
                    body={page=1, size=50, userId="{user}"}},
                list = "stationList", id = "id", name = "name"
            }
        },
        -- Errors arrive with HTTP 200. These codes mean the session is over.
        accept = {success=true},
        expired = {code={2101017, 2101018, 2101019, 2101020, 2101021, 2101023, 2101025}}
    },
    settings = {
        {key="pricePerKwh", type="number", label="Price per kWh (0 = off)",
            default=0.28, min=0, max=1000000},
        {key="currency", type="select", label="Currency", default="EUR",
            options={"EUR", "USD", "GBP", "CHF", "CAD", "AUD", "JPY", "CNY",
                "BRL", "PLN", "CZK", "SEK", "HUF", "TRY", "ILS", "UAH"}},
        {key="barColor", type="color", label="Chart color", default="#FFFFFF"},
        {key="chartStyle", type="select", label="Chart style", default="Bars", options={"Bars", "Curve"}}
    },
    requests = function(ctx)
        local now, view = ctx.time, ctx.history
        local result = {power = post("realTime", {}, 300)}
        daily(result, now, now.year, now.month)
        yearly(result, now, now.year)
        if view then
            if not view.yearly then daily(result, now, view.year, view.month) end
            yearly(result, now, view.year)
        end
        return result
    end,
    render = function(ctx)
        local now, feeds = ctx.time, ctx.feeds
        local title = ctx.connected and "Solar" or "Solar · Demo"
        if not ctx.connected and not next(feeds) then feeds = demo(now) end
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
        for name, reply in pairs(feeds) do
            -- Monthly generation is an independent reading, not another daily sample.
            local totals = string.sub(name, 1, 1) == "y"
            local items = type(reply) == "table" and reply.stationDataItems
            for _, item in ipairs(type(items) == "table" and items or {}) do
                local value = reading(item.generationValue)
                local month = reading(item.year) and reading(item.month)
                    and months[(item.year - now.year + 2) * 12 + item.month]
                if value and month and month.month == item.month then
                    if totals then
                        month.total, found = value, true
                    elseif month.days[item.day] ~= nil then
                        month.days[item.day], found = value, true
                    end
                end
            end
        end
        -- The monthly total is read once a day. Complete daily readings overtake it sooner.
        local latest, sum = months[#months], 0
        for _, value in ipairs(latest.days) do sum = sum and value and sum + value end
        if sum and latest.total and sum > latest.total then latest.total = nil end
        -- A plant that stopped reporting must not look like it is still producing.
        local current, power, status = "–", feeds.power, ctx.status.feeds.power or {}
        if type(power) == "table" and not status.stale then
            local watts, seen = reading(power.generationPower), tonumber(power.lastUpdateTime)
            local age = seen and (status.updated or seen) - seen
            if watts and age and age >= 0 and age <= 900 then
                current, found = string.format("%.0f W", watts), true
            end
        end
        if not found then return ui.card {ui.text(title), ui.text("No readings yet")} end
        local rate = ctx.settings.pricePerKwh
        return ui.card {ui.history {
            title=title, current=current, unit="kWh", color=ctx.settings.barColor, months=months,
            style=string.lower(ctx.settings.chartStyle),
            price=rate > 0 and {rate=rate, currency=ctx.settings.currency} or nil
        }}
    end
}
