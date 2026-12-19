-- Leave JSON · GET empty. Select a location in the first Weather widget.
return {
    name = "Weather outlook",
    sizes = {{1, 1}, {2, 1}, {2, 2}},
    provider = "weather",
    forecast = true,
    settings = {
        {key="accent", type="color", label="Accent", default="#60A5FA"},
        {key="rain", type="boolean", label="Show rain", default=true},
        {key="label", type="text", label="Place label", default=""}
    },
    render = function(ctx)
        local data = ctx.data
        local place = ctx.settings.label
        if place == "" then place = data.location or ctx.i18n("weather") end
        local current = ui.column {
            ui.row {ui.icon("thermometer", {color=ctx.settings.accent}), ui.text(place)},
            ui.number(data.formatted or "–")
        }
        if ctx.size.width == 1 then return current end
        local forecast = data.forecast or {}
        local daily = forecast.daily or {}
        local function day(n)
            local d = daily[n]
            if not d or not d.temperature_2m_min or not d.temperature_2m_max then
                return ui.text("–")
            end
            local label = string.sub(d.time, 6, 10)
            if ctx.settings.rain and d.precipitation_sum then
                label = label .. string.format(" · %.1f mm", d.precipitation_sum)
            end
            return ui.column {
                ui.badge(label, {color=ctx.settings.accent}),
                ui.text(ctx.format.temperature(d.temperature_2m_min) .. " / " ..
                    ctx.format.temperature(d.temperature_2m_max))
            }
        end
        local top = ui.grid {columns=2, current, day(1)}
        if ctx.size.height == 1 then return ui.card {top} end
        return ui.card {top, ui.grid {columns=2, day(2), day(3)}}
    end
}
