return {
    name = "Stocks", size = {1, 1}, provider = "stocks", refresh = 60,
    render = function(ctx)
        local data, t = ctx.data, ctx.i18n
        local value = t(not data.configured and "notSet"
            or data.failed and "marketUnavailable" or "marketLoading")
        if data.price then value = data.formatted or ctx.format.currency(data.price, data.currency) end
        local lines = {
            ui.row {top=0, ui.text(data.configured and data.symbol or t(data.kind), {size=20, height=24, min=10})},
            ui.row {top=26, ui.text(value, {size=34, height=42, min=10})}
        }
        local change = data.change
        local detail = {top=70, gap=0}
        local label = t(data.configured and "marketChangeUnavailable" or "configureInSettings")
        local color, width = "secondary", data.configured and 152 or nil
        if change then
            if math.abs(change) < 0.005 then change = 0 end
            label = change == 0 and "0.00%" or string.format("%+.2f%%", change)
            color = "white"
            if change ~= 0 then
                color = change > 0 and "success" or "danger"
                table.insert(detail, ui.icon(change > 0 and "market-up" or "market-down",
                    {size=18, color=color, offset=3}))
                table.insert(detail, ui.spacer(5))
                width = 129
            end
        end
        table.insert(detail, ui.text(label, {size=18, weight=550, tracking=0,
            color=color, opacity=change and 1 or 0.65, min=12, width=width, height=24}))
        if data.age then
            table.insert(detail, ui.spacer(16))
            table.insert(detail, ui.text(data.age, {size=14, weight=450, tracking=0,
                color="secondary", opacity=0.78, min=10, offset=3, height=20}))
        end
        table.insert(lines, ui.row(detail))
        if data.failed and data.price then
            table.insert(lines, ui.row {top=96, ui.text(t("lastReading"), {size=10, height=14})})
        end
        return ui.column(lines)
    end
}
