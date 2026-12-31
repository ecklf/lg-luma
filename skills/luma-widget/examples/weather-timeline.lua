-- Choose a city in Weather. Leave JSON · GET empty to share its forecast.
-- At 4×2: 24 hours and six days. At 2×2: 12 hours and three days.
local weekdays = {
    en={"Mon","Tue","Wed","Thu","Fri","Sat","Sun"}, de={"Mo","Di","Mi","Do","Fr","Sa","So"},
    es={"Lun","Mar","Mié","Jue","Vie","Sáb","Dom"}, ca={"Dl","Dt","Dc","Dj","Dv","Ds","Dg"},
    pt={"Seg","Ter","Qua","Qui","Sex","Sáb","Dom"}, it={"Lun","Mar","Mer","Gio","Ven","Sab","Dom"},
    ru={"Пн","Вт","Ср","Чт","Пт","Сб","Вс"}, uk={"Пн","Вт","Ср","Чт","Пт","Сб","Нд"},
    pl={"Pon","Wt","Śr","Czw","Pt","Sob","Ndz"}, fr={"Lun","Mar","Mer","Jeu","Ven","Sam","Dim"},
    vi={"T2","T3","T4","T5","T6","T7","CN"}, nl={"Ma","Di","Wo","Do","Vr","Za","Zo"},
    sv={"Mån","Tis","Ons","Tor","Fre","Lör","Sön"}, cs={"Po","Út","St","Čt","Pá","So","Ne"},
    hu={"H","K","Sze","Cs","P","Szo","V"}, bg={"Пн","Вт","Ср","Чт","Пт","Сб","Нд"},
    he={"ב׳","ג׳","ד׳","ה׳","ו׳","שבת","א׳"}, zh={"周一","周二","周三","周四","周五","周六","周日"},
    el={"Δευ","Τρί","Τετ","Πέμ","Παρ","Σάβ","Κυρ"},
    tr={"Pzt","Sal","Çar","Per","Cum","Cmt","Paz"},
    ["zh-tw"]={"週一","週二","週三","週四","週五","週六","週日"},
    ko={"월","화","수","목","금","토","일"},
    hr={"Pon","Uto","Sri","Čet","Pet","Sub","Ned"}
}
local cool, warm = "#91C9FF", "#FFD285"
local function object(value) return type(value) == "table" and value or {} end
local function number(value) return type(value) == "number" and value or nil end
local function fraction(value, scale) return math.min(1, math.max(0, (number(value) or 0) / scale)) end

return {
    name = "Weather Forecast", sizes = {{4, 2}, {2, 2}},
    provider = "weather", forecast = true, refresh = 900,
    render = function(ctx)
        local d, t = object(ctx.data), ctx.i18n
        local f = object(d.forecast)
        local hours, days = object(f.hourly), object(f.daily)
        local wide = ctx.size.width == 4
        local count = wide and 12 or 6
        local gap = 6
        local show = d.icons ~= "none"
        local function icon(row, size)
            if type(row.icon) ~= "string" then return ui.spacer(size) end
            return ui.weatherIcon(row.icon, {icons=d.icons, size=size})
        end
        local function degrees(value, withUnit)
            return number(value) and ctx.format.temperature(value, not withUnit) or "–"
        end
        if #hours == 0 and #days == 0 then
            if not number(d.temperature) then
                local status = t(not d.location and "setWeatherLocation"
                    or d.loading and "loadingWeather" or "weatherUnavailable")
                return ui.card {
                    ui.row {top=0, ui.text(t("weatherForecast"), {size=24, weight=550})},
                    ui.row {top=44, ui.text(status, {size=22, min=16, wrap=true, color="secondary", opacity=0.78})}
                }
            end
            -- A saved reading can arrive before the forecast intervals.
            local reading = {top=0, ui.text(degrees(d.temperature, true), {size=28})}
            if d.failed then table.insert(reading, ui.icon("wifi-off", {size=22,offset=6})) end
            return ui.card {ui.row(reading)}
        end

        -- Use the forecast location's clock, including when the strip crosses midnight.
        local current = object(f.current).time
        local n = math.min(count, math.ceil(#hours / 2))
        local low, high = math.huge, -math.huge
        for i = 1, n do
            local v = number(object(hours[i*2-1]).temperature_2m)
            if v then low, high = math.min(low, v), math.max(high, v) end
        end
        local bars = {equal=true, top=0, gap=gap}
        local temps = {equal=true, top=show and 106 or 128, gap=gap}
        local icons = {equal=true, top=144, gap=gap}
        local times = {equal=true, top=184, gap=gap}
        for i = 1, n do
            local h = object(hours[i*2-1])
            local v = number(h.temperature_2m)
            local time = type(h.time) == "string" and h.time or ""
            local now = not d.failed and type(current) == "string" and #time == 16
                and string.sub(time,1,13) == string.sub(current,1,13)
            bars[i] = ui.band {height=show and 96 or 116, footer=show and 122 or 102,
                upper=fraction(h.sunshine_duration, 3600),
                lower=math.min(0.8, fraction(h.precipitation, 6.25)),
                point=v and (v-low+2)/(high-low+4), highlight=now, color=now and "#B7C4FF" or "white"}
            temps[i] = ui.text(degrees(v, i==1), {size=28,weight=550,color=v and v<=0 and cool or "white"})
            icons[i] = icon(h, 32)
            times[i] = ui.text(#time==16 and string.sub(time,12,16) or "–",
                {size=20,weight=now and 650 or 450,color=now and "#C5CFFF" or "#FFFFFFC8"})
        end
        local rows = {}
        if n > 0 then
            if d.failed then times[1] = ui.icon("wifi-off", {size=22}) end
            table.insert(rows, ui.row(bars))
            table.insert(rows, ui.row(temps))
            if show then table.insert(rows, ui.row(icons)) end
            table.insert(rows, ui.row(times))
        end
        local names = weekdays[ctx.locale.language] or weekdays.en
        -- Match the hourly gutter so each day spans exactly two tiles.
        local week = {gap=gap, columns=math.min(#days, count / 2)}
        for i = 1, week.columns do
            local day = object(days[i])
            local name = names[day.weekday] or (type(day.time)=="string" and #day.time==10 and string.sub(day.time,6)) or "–"
            local row = {top=show and 16 or 22, left=16, right=16, gap=0, equal=true,
                ui.text(name,{size=20,opacity=0.85})}
            if d.failed and n == 0 and i == 1 then
                table.insert(row, ui.icon("wifi-off", {size=22}))
            elseif show then
                table.insert(row, icon(day, 24))
            end
            table.insert(row, ui.text(degrees(day.temperature_2m_min), {size=20,color=cool}))
            table.insert(row, ui.text(degrees(day.temperature_2m_max), {size=20,color=warm}))
            table.insert(week, ui.row(row))
        end
        if #week > 0 then table.insert(rows, ui.grid(week)) end
        return ui.card(rows)
    end
}
