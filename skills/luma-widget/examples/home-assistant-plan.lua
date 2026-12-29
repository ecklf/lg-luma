-- A picture of two rooms that follows their Home Assistant lights, with a button for each.
-- Save one 320×192 picture per combination in Home Assistant as config/www/luma/plan-00.png
-- to plan-11.png. The first digit is light 1, the second light 2, and 1 means on. Everyone on
-- your network can open files in www. Enter the server address and a long-lived access token
-- on the TV, never here. Preview with home-assistant-plan.json.
local keys = {"first", "second"}
local function state(ctx, key)
    local light = ctx.live[ctx.settings[key]]
    return light and (light.state == "on" or light.state == "off") and light.state or nil
end
-- Without both states, no picture would be right.
local function picture(ctx)
    local first, second = state(ctx, "first"), state(ctx, "second")
    if not first or not second then return nil end
    local name = (first == "on" and "1" or "0") .. (second == "on" and "1" or "0")
    return "/local/luma/plan-" .. name .. ".png"
end
return {
    sdk = 2, name = "House", size = {2, 2}, refresh = 300,
    connection = {server = "lan", token = "bearer", expired = {type = {"auth_invalid"}}},
    settings = {
        {key="first", type="text", label="Light 1", default="light.living_room"},
        {key="second", type="text", label="Light 2", default="light.kitchen"}
    },
    live = function(ctx)
        return {path = "/api/websocket", send = {
            {after = {type = "auth_required"}, message = {type = "auth", access_token = "{token}"}},
            {after = {type = "auth_ok"}, message = {
                id = 1, type = "subscribe_entities",
                entity_ids = {ctx.settings.first, ctx.settings.second}
            }}
        }}
    end,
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
    -- The lights pick the picture. Luma keeps each one, so going back to it is instant.
    requests = function(ctx)
        local path = picture(ctx)
        return path and {plan = {path = path, image = true, refresh = 86400}} or {}
    end,
    actions = function(ctx)
        local result = {}
        for _, key in ipairs(keys) do
            result[key] = {
                path = "/api/services/homeassistant/toggle", body = {entity_id = ctx.settings[key]}
            }
        end
        return result
    end,
    render = function(ctx)
        local rows = {side = picture(ctx) and ui.image("plan", {width = 412, height = 248})
            or ui.text("No picture")}
        for _, key in ipairs(keys) do
            local light, now = ctx.live[ctx.settings[key]] or {}, state(ctx, key)
            local name = light.name
            if type(name) ~= "string" or name == "" or #name > 80 then name = ctx.settings[key] end
            table.insert(rows, ui.tile(name, {
                id = key, state = now or "unknown", action = now and key or nil
            }))
        end
        return ui.card(rows)
    end
}
