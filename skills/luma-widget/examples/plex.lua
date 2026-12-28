-- Posters of what to continue watching on a Plex Media Server. Each poster's address comes
-- from the list, so it is requested once the list has arrived. Enter the server address and
-- your X-Plex-Token on the TV, never here. Preview with plex.json, without posters.
local function items(ctx)
    local list = type(ctx.feeds.list) == "table" and ctx.feeds.list.MediaContainer
    if type(list) ~= "table" then return nil end
    if type(list.Hub) == "table" and type(list.Hub[1]) == "table" then list = list.Hub[1] end
    return type(list.Metadata) == "table" and list.Metadata or {}
end

local function poster(item)
    for _, key in ipairs({"grandparentThumb", "parentThumb", "thumb"}) do
        if type(item[key]) == "string" and item[key] ~= "" then return item[key] end
    end
end

return {
    sdk = 2, name = "Continue watching", size = {3, 2}, refresh = 600,
    connection = {server = "lan", token = {header = "X-Plex-Token"}},
    requests = function(ctx)
        -- Leaving out summaries and cast keeps the list within the 64 KiB limit.
        local result = {list = {path = "/hubs/continueWatching", query = {
            ["X-Plex-Container-Size"] = 4, excludeFields = "summary",
            excludeElements = "Genre,Role,Director,Writer,Country,Media,Guid,Image"
        }}}
        for i, item in ipairs(items(ctx) or {}) do
            local path = i <= 4 and poster(item)
            if path then
                result["poster" .. i] = {path = "/photo/:/transcode", image = true, refresh = 86400,
                    query = {width = 240, height = 360, minSize = 1, url = path}}
            end
        end
        return result
    end,
    render = function(ctx)
        local list = items(ctx)
        if not list or #list == 0 then
            return ui.card {ui.text("Continue watching"), ui.text(list and "Nothing yet" or "No reading yet")}
        end
        local row = {gap = 16}
        for i = 1, math.min(4, #list) do
            table.insert(row, ui.image("poster" .. i, {width = 160, height = 240}))
        end
        return ui.card {ui.row(row)}
    end
}
