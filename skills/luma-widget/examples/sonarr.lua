-- Upcoming downloads in Sonarr. Copy the API key from Settings → General, then enter
-- the server address and key on the TV. Never put them here. Preview with sonarr.json.
return {
    sdk = 2, name = "Sonarr", size = {2, 1}, refresh = 300,
    connection = {server = "lan", token = {header = "X-Api-Key"}},
    requests = {
        queue = {path = "/api/v3/queue", query = {pageSize = 2}}
    },
    render = function(ctx)
        local queue = ctx.feeds.queue
        if type(queue) ~= "table" or type(queue.records) ~= "table" then
            return ui.card {ui.text("Sonarr"), ui.text("No reading yet")}
        end
        local rows = {ui.text("Sonarr · " .. string.format("%d", queue.totalRecords or #queue.records))}
        for i = 1, math.min(2, #queue.records) do
            local title = queue.records[i].title
            if type(title) == "string" and title ~= "" and #title <= 96 then
                table.insert(rows, ui.text(title))
            end
        end
        if #rows == 1 then table.insert(rows, ui.text("Queue is empty")) end
        return ui.card(rows)
    end
}
