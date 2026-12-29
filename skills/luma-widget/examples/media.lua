-- Supply a read-only feed matching media.json. Optionally bind "player"
-- to an installed app. It opens the app, not an arbitrary URL from the feed.
return {
    name = "Watch next", sizes = {{2, 1}, {2, 2}}, refresh = 600,
    render = function(ctx)
        local queue = ctx.data.queue
        assert(type(queue) == "table")
        local tall = ctx.size.height == 2
        local rows = {tall and ui.text("Watch next") or nil}
        for i = 1, math.min(tall and 4 or 2, #queue) do
            local entry = queue[i]
            assert(type(entry.title) == "string" and type(entry.summary) == "string")
            table.insert(rows, ui.button {
                id = entry.id, label = entry.title, detail = entry.summary, action = "player"
            })
        end
        if #queue == 0 then rows = {ui.text("Watch next"), ui.text("Queue empty")} end
        return ui.card(rows)
    end
}
