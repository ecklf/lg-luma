-- Up to three Home Assistant lights or switches that change on screen as they change at home.
-- OK on a button toggles it. Enter the server address and a long-lived access token under
-- Configure, never here. Preview with home-assistant-lights.json.
local keys = {"first", "second", "third"}
return {
    name = "Lights", size = {2, 1}, refresh = 300,
    connection = {server = "lan", token = "bearer", expired = {type = {"auth_invalid"}}},
    settings = {
        {key="first", type="text", label="Entity 1", default="light.living_room"},
        {key="second", type="text", label="Entity 2", default="light.kitchen"},
        {key="third", type="text", label="Entity 3", default=""}
    },
    live = function(ctx)
        local entities = {}
        for _, key in ipairs(keys) do
            if ctx.settings[key] ~= "" then table.insert(entities, ctx.settings[key]) end
        end
        if #entities == 0 then return nil end
        return {path = "/api/websocket", reset = true, send = {
            {after = {type = "auth_required"}, message = {type = "auth", access_token = "{token}"}},
            {after = {type = "auth_ok"},
                message = {id = 1, type = "subscribe_entities", entity_ids = entities}}
        }}
    end,
    -- Home Assistant sends every state once (a), then only what changed (c) or is gone (r).
    update = function(ctx, message)
        if message.success == false then return nil, message.error.message end
        if message.type ~= "event" then return nil end
        local lights = ctx.live
        for id, light in pairs(message.event.a or {}) do
            lights[id] = {state = light.s, name = light.a.friendly_name}
        end
        for id, change in pairs(message.event.c or {}) do
            local new = change["+"] or {}
            if lights[id] and new.s then lights[id].state = new.s end
        end
        for _, id in ipairs(message.event.r or {}) do lights[id] = nil end
        return lights
    end,
    render = function(ctx)
        local buttons = {}
        for _, key in ipairs(keys) do
            local entity = ctx.settings[key]
            if entity ~= "" then
                local light = ctx.live[entity] or {}
                local name = light.name
                if type(name) ~= "string" or name == "" or #name > 80 then name = entity end
                local known = light.state == "on" or light.state == "off"
                table.insert(buttons, ui.button {
                    id = key, label = name, icon = "lightbulb",
                    state = known and light.state or "unknown",
                    action = {
                        path = "/api/services/homeassistant/toggle", body = {entity_id = entity}
                    }
                })
            end
        end
        if #buttons == 0 then return ui.card {ui.text("Lights"), ui.text("No entities")} end
        return ui.card {ui.grid(buttons)}
    end
}
