-- Choose a city in Weather. Leave JSON · GET empty to share its forecast.
-- At 4×2: the next 24 hours and a week. At 2×2: 12 hours and four days.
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
    ["zh-tw"]={"週一","週二","週三","週四","週五","週六","週日"}
}
local cool, warm = "#91C9FF", "#FFD285"
local function object(value) return type(value) == "table" and value or {} end
local function number(value) return type(value) == "number" and value or nil end
local function fraction(value, scale) return math.min(1, math.max(0, (number(value) or 0) / scale)) end

return {
    name = "Weather forecast", sizes = {{4, 2}, {2, 2}},
    provider = "weather", forecast = true, refresh = 900,
    render = function(ctx)
        local d, t = object(ctx.data), ctx.i18n
        local f = object(d.forecast)
        local hours, days = object(f.hourly), object(f.daily)
        local wide = ctx.size.width == 4
        local count = wide and 12 or 6
        local show = d.icons ~= "none"
        local function icon(row, size, offset)
            if type(row.icon) ~= "string" then return ui.spacer(size) end
            return ui.weatherIcon(row.icon, {icons=d.icons, size=size, offset=offset})
        end
        local function degrees(value)
            return number(value) and ctx.format.temperature(value, true) or "–"
        end
        if not number(d.temperature) then
            return ui.card {ui.text(t(not d.location and "setWeatherLocation"
                or d.loading and "loadingWeather" or "weatherUnavailable"))}
        end
        local detail = d.condition or t("weather")
        if d.show_location and d.location then detail = d.location .. " · " .. detail end
        local header = {top=0, gap=wide and 16 or 10, fit=true}
        if show then table.insert(header, icon(d, 46, 2)) end
        table.insert(header, ui.text(ctx.format.temperature(d.temperature),
            {size=42,min=32,tracking=-0.05}))
        if d.failed then table.insert(header, ui.icon("wifi-off", {size=22,offset=15})) end
        table.insert(header, ui.text(detail, {size=wide and 26 or 22,offset=12,opacity=0.9,
            width=wide and 650 or 242}))
        local current = object(f.current).time
        local date = type(current) == "string" and string.sub(current, 1, 10) or nil
        local today, nextDay = {}, 1
        for i = 1, math.min(#days, 7) do
            local day = object(days[i])
            if type(day.time) == "string" and (not date or day.time == date) then
                today, nextDay = day, i + 1
                break
            end
        end
        if number(today.temperature_2m_min) or number(today.temperature_2m_max) then
            table.insert(header, ui.text(degrees(today.temperature_2m_min), {size=22,offset=14,color=cool}))
            table.insert(header, ui.text(degrees(today.temperature_2m_max), {size=22,offset=14,color=warm}))
        end
        if #hours == 0 and #days == 0 then return ui.card {ui.row(header)} end

        -- Use the forecast location's clock, including when the strip crosses midnight.
        local n = math.min(count, math.ceil(#hours / 2))
        local low, high = math.huge, -math.huge
        for i = 1, n do
            local v = number(object(hours[i*2-1]).temperature_2m)
            if v then low, high = math.min(low, v), math.max(high, v) end
        end
        local bars = {equal=true, top=62, gap=6}
        local temps = {equal=true, top=show and 136 or 158, gap=6}
        local icons = {equal=true, top=166, gap=6}
        local times = {equal=true, top=198, gap=6}
        for i = 1, n do
            local h = object(hours[i*2-1])
            local v = number(h.temperature_2m)
            local time = type(h.time) == "string" and h.time or ""
            local now = not d.failed and type(current) == "string" and #time == 16
                and string.sub(time,1,13) == string.sub(current,1,13)
            bars[i] = ui.band {height=show and 66 or 88, footer=show and 102 or 80,
                upper=fraction(h.sunshine_duration, 3600),
                lower=math.min(0.8, fraction(h.precipitation, 6.25)),
                point=v and (v-low+2)/(high-low+4), highlight=now, color=now and "#B7C4FF" or "white"}
            temps[i] = ui.text(degrees(v), {size=24,weight=550,color=v and v<=0 and cool or "white"})
            icons[i] = icon(h, 28)
            times[i] = ui.text(#time==16 and string.sub(time,12,16) or "–",
                {size=18,weight=now and 650 or 450,color=now and "#C5CFFF" or "#FFFFFFC8"})
        end
        local rows = {ui.row(header)}
        if n > 0 then
            table.insert(rows, ui.row(bars))
            table.insert(rows, ui.row(temps))
            if show then table.insert(rows, ui.row(icons)) end
            table.insert(rows, ui.row(times))
        end
        local names = weekdays[ctx.locale.language] or weekdays.en
        local week = {gap=12,columns=wide and 6 or 3}
        for i = nextDay, math.min(#days, nextDay + week.columns - 1) do
            local day = object(days[i])
            local name = names[day.weekday] or (type(day.time)=="string" and #day.time==10 and string.sub(day.time,6)) or "–"
            local row = {top=13,left=6,gap=9,fit=true,ui.text(name,{size=20,opacity=0.85})}
            if show then table.insert(row, icon(day, 24)) end
            table.insert(row, ui.text(degrees(day.temperature_2m_min), {size=20,color=cool}))
            table.insert(row, ui.text(degrees(day.temperature_2m_max), {size=20,color=warm}))
            table.insert(week, ui.row(row))
        end
        if #week > 0 then table.insert(rows, ui.grid(week)) end
        return ui.card(rows)
    end
}
