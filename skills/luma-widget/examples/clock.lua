return {
    name = "Clock", size = {1, 1}, refresh = 60,
    render = function(ctx)
        local t = ctx.time
        return ui.card {
            ui.text(ctx.settings.title or "Local time", {style = "caption"}),
            ui.number(string.format("%02d:%02d", t.hour, t.minute)),
            ui.progress((t.hour * 60 + t.minute) / 1440)
        }
    end
}
