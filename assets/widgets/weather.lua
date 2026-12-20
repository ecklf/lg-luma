return {
    name = "Weather", size = {2, 2}, provider = "weather", refresh = 900,
    render = function(ctx)
        local d, t = ctx.data, ctx.i18n
        local small, style = d.small, d.style
        local reading = d.temperature ~= nil
        local place = d.location or t("weather")
        local detail = d.show_location and place or t("weather")
        local label = t(not d.location and "setWeatherLocation"
            or d.loading and "loadingWeather" or "weatherUnavailable")
        if reading then
            label = d.formatted or ctx.format.temperature(d.temperature)
            detail = d.show_location and d.location and (place .. " · " .. d.condition) or d.condition
        end
        local lines = {}
        local function line(top, left, item)
            table.insert(lines, ui.row {top=top, left=left, item})
        end
        local function icon(size)
            return ui.weatherIcon(d.icon or "partly-cloudy", {size=size, icons=d.icons})
        end
        local function detail_line(row)
            if reading and d.failed then
                row.fit = true
                table.insert(row, ui.icon("wifi-off", {size=small and 18 or 24,
                    offset=small and 1 or 3, color="secondary", opacity=0.78}))
            end
            table.insert(lines, ui.row(row))
        end
        local show = d.icons ~= "none"
        if style == "one_line" and reading then
            local size, gap = small and 24 or 32, small and 8 or 12
            local inset = show and size + 12 or 0
            if show then line(0, 0, icon(size)) end
            local font = {size=small and 18 or 26, weight=450, color="secondary", opacity=0.78, height=36}
            detail_line {top=0, left=inset, fit=true, gap=gap,
                ui.text(label, font), ui.text(detail, font)}
        elseif small or style == "one_line" then
            if show then line(0, 0, icon(48)) end
            line(0, show and 60 or 0, ui.text(label, {size=reading and 48 or small and 20 or 24,
                min=reading and 16 or 14, tracking=-0.025, height=58, wrap=not reading}))
            detail_line {top=66, ui.text(detail, {size=18, weight=450, tracking=0,
                height=26, color="secondary", opacity=0.78})}
        else
            local compact = style == "compact"
            local visible = show and style ~= "no_icon"
            local inset = compact and 44 or visible and 168 or 0
            local shift = not reading and d.location and not d.show_location and 64 or 0
            if visible then
                local y = compact and (reading and 116 or 90) or (reading and 18 or 64)
                line(y - shift, 0, icon(compact and 32 or 144))
            end
            if reading then
                line(0, compact and 0 or inset, ui.text(label, {size=compact and 88 or 112,
                    min=24, tracking=-0.055, color="secondary", opacity=0.96}))
                detail_line {top=compact and 116 or 134, left=visible and inset or 0, ui.text(detail,
                    {size=compact and 26 or 28, weight=450, min=24, color="secondary", opacity=0.78})}
            else
                if shift == 0 then
                    line(0, 0, ui.text(place, {size=30, min=24, weight=550, color="secondary", opacity=0.85}))
                end
                line(86 - shift, inset, ui.text(label, {size=d.location and 40 or 28,
                    min=24, tracking=-0.025, color="secondary", opacity=d.location and 0.85 or 0.92,
                    wrap=not d.location}))
            end
        end
        return ui.column(lines)
    end
}
