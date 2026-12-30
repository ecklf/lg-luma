-- Import with settings {}. Preview with solar.json or {} for the empty state.
-- For live data, enter the bridge's /solar.json URL separately and enable LAN.
local function reading(n)
    assert(type(n) == "number" and n >= 0 and n < math.huge, "Invalid solar reading")
    return n
end

local function label(text)
    return ui.text(text, {size=20, weight=550})
end

local function detail(text)
    return ui.text(text, {size=18, opacity=0.8})
end

return {
    name = "Solar", sizes = {{1, 1}, {2, 1}}, refresh = 300,
    render = function(ctx)
        local data = ctx.data
        local header = {top=0, ui.icon("weather-sun", {size=24, color="#FFBD49"}), label("Solar")}
        if (not ctx.status.data and type(data) ~= "table") or (type(data) == "table" and not next(data)) then
            return ui.card {ui.row(header), ui.text("No readings yet")}
        end
        assert(type(data) == "table")
        local state = data.status
        assert(state == "online" or state == "offline" or state == "alarm")

        -- A successful GET may still be yesterday's last report from the inverter.
        local feed = ctx.status.data
        local age = feed and type(data.updatedAt) == "number" and ctx.time.unix - data.updatedAt
        local delayed = feed and (feed.stale or not age or age < -60 or age > 900)
        local status = state == "alarm" and "Alarm" or state == "offline" and "Offline"
            or delayed and "Delayed" or not feed and "Preview"
            or (age < 60 and "Just now" or math.floor(age / 60) .. " min ago")
        local power = "–"
        if state == "online" and not delayed then
            power = string.format("%.0f W", reading(data.watts))
        end
        local today = "–"
        local sinceMidnight = feed and (ctx.time.hour * 3600 + ctx.time.minute * 60 + ctx.time.unix % 60)
        if data.todayKwh ~= nil and (not feed or (age and age >= -60 and age <= sinceMidnight)) then
            today = string.format("%.2f kWh", reading(data.todayKwh))
        end
        if ctx.size.width == 1 then
            table.insert(header, ui.text("· " .. status, {size=18, opacity=0.8, offset=2}))
            return ui.card {
                ui.row(header),
                ui.row {top=27, ui.number(power, {size=42, weight=600})},
                ui.row {top=82, detail("Today · " .. today)}
            }
        end
        local total = data.totalKwh and string.format("%.2f kWh", reading(data.totalKwh)) or "–"
        return ui.card {ui.grid {columns=2, gap=24,
            ui.column {ui.row(header), ui.number(power), detail(status)},
            ui.column {label("Today"), ui.number(today), detail("Total · " .. total)}
        }}
    end
}
