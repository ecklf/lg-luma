-- Up to three Home Assistant lights or switches. OK on a row toggles it. Enter the server
-- address and a long-lived access token on the TV, never here.
-- Preview with home-assistant-lights.json.
local keys = {"first", "second", "third"}
return {
    sdk = 2, name = "Lights", size = {2, 1}, refresh = 60,
    connection = {server = "lan", token = "bearer"},
    settings = {
        {key="first", type="text", label="Entity 1", default="light.living_room"},
        {key="second", type="text", label="Entity 2", default="light.kitchen"},
        {key="third", type="text", label="Entity 3", default=""}
    },
    requests = function(ctx)
        local result = {}
        for _, key in ipairs(keys) do
            local entity = ctx.settings[key]
            if entity ~= "" then result[key] = {path = "/api/states/" .. entity} end
        end
        return result
    end,
    actions = function(ctx)
        local result = {}
        for _, key in ipairs(keys) do
            local entity = ctx.settings[key]
            if entity ~= "" then
                result[key] = {path = "/api/services/homeassistant/toggle", body = {entity_id = entity}}
            end
        end
        return result
    end,
    render = function(ctx)
        local rows = {}
        for _, key in ipairs(keys) do
            local entity, light = ctx.settings[key], ctx.feeds[key]
            if entity ~= "" then
                light = type(light) == "table" and light or {}
                local info = type(light.attributes) == "table" and light.attributes or {}
                local name = info.friendly_name
                if type(name) ~= "string" or name == "" or #name > 80 then name = entity end
                local known = light.state == "on" or light.state == "off"
                table.insert(rows, ui.item(name .. " · " .. (known and light.state or "?"), {
                    id = key, action = known and key or nil
                }))
            end
        end
        if #rows == 0 then rows = {ui.text("Lights"), ui.text("No entities")} end
        return ui.card(rows)
    end
}
