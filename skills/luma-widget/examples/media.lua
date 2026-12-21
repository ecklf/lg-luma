-- Supply a read-only feed matching media.json. Optionally bind "player"
-- to an installed app. It opens the app, not an arbitrary URL from the feed.
return {
    name = "Watch next", sizes = {{2, 1}, {2, 2}}, refresh = 600,
    render = function(ctx)
        local queue = ctx.data.queue
        assert(type(queue) == "table")
        local rows = {ui.text("Watch next")}
        local limit = ctx.size.height * 3 - 1
        for i = 1, math.min(limit, #queue) do
            local entry = queue[i]
            assert(type(entry.title) == "string" and type(entry.summary) == "string")
            table.insert(rows, ui.item(entry.title, {
                id=entry.id, detail=entry.summary, action="player"
            }))
        end
        if #queue == 0 then table.insert(rows, ui.text("Queue empty")) end
        return ui.card(rows)
    end
}
