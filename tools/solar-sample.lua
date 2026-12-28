-- Development only. Made-up production for `pnpm dev:solar`, captures and chart tests, which
-- replace the marked line with solar-history.lua. Luma never bundles or installs this file.
local widget = (function()
--[[solar-history.lua]]
end)()

local function days(year, month)
    if month == 2 and year % 4 == 0 and (year % 100 ~= 0 or year % 400 == 0) then return 29 end
    return ({31,28,31,30,31,30,31,31,30,31,30,31})[month]
end

local function sample(now)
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
    return {power={generationPower=482, lastUpdateTime=0}, days={stationDataItems=items}}
end

-- Nothing to sign in to, so the card renders right away.
local render = widget.render
widget.sdk, widget.connection, widget.requests = nil, nil, nil
widget.render = function(ctx)
    ctx.feeds = sample(ctx.time)
    return render(ctx)
end
return widget
