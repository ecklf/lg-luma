return {
    name = "Greeting", size = {4, 1}, provider = "greeting",
    render = function(ctx)
        local lines = {}
        if ctx.data.show_date then
            table.insert(lines, ui.row {
                center = true,
                ui.text(ctx.format.date(), {size=18.4, weight=600, tracking=0.12,
                    color="secondary", opacity=0.72, height=32.8})
            })
        end
        table.insert(lines, ui.row {
            center = true,
            ui.text(ctx.data.greeting, {size=90.4, weight=500, tracking=-0.065,
                leading=1.05, min=8})
        })
        return ui.column(lines)
    end
}
