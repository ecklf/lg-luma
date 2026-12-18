return {
    name = "Open-Meteo", size = {2, 1}, refresh = 1800,
    render = function(ctx)
        local daily = ctx.data.daily
        local low, high = daily.temperature_2m_min, daily.temperature_2m_max
        return ui.card {
            ui.text(ctx.settings.city or "Open-Meteo"),
            ui.number(string.format("%.0f° – %.0f°", low[1], high[1])),
            ui.text(string.format("%s  %.0f°   %s  %.0f°",
                daily.time[2], high[2], daily.time[3], high[3]), {style = "caption"})
        }
    end
}
