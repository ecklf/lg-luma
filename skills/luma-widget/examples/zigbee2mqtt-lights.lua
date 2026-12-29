-- Up to three Zigbee2MQTT lights or switches, without Home Assistant. OK on a button toggles it.
-- Enter the address and login of your MQTT broker under Configure, never here.
-- Preview with zigbee2mqtt-lights.json.
local keys = {"first", "second", "third"}
local function topic(ctx, key)
    local device = ctx.settings[key]
    return device ~= "" and ctx.settings.base .. "/" .. device or nil
end
return {
    name = "Zigbee lights", size = {2, 1}, refresh = 300,
    connection = {server = "lan", protocol = "mqtt"},
    settings = {
        {key="first", type="text", label="Device 1", default="living_room"},
        {key="second", type="text", label="Device 2", default="kitchen"},
        {key="third", type="text", label="Device 3", default=""},
        {key="base", type="text", label="Base topic", default="zigbee2mqtt"}
    },
    live = function(ctx)
        local topics, send = {}, {}
        for _, key in ipairs(keys) do
            local device = topic(ctx, key)
            if device then
                topics[key] = device
                -- The broker does not keep states unless a device is set to retain, so ask.
                table.insert(send, {topic = device .. "/get", message = {state = ""}})
            end
        end
        return next(topics) and {topics = topics, send = send} or nil
    end,
    render = function(ctx)
        local buttons = {}
        for _, key in ipairs(keys) do
            local device = topic(ctx, key)
            if device then
                local light = ctx.live[key]
                local state = type(light) == "table" and light.state or nil
                table.insert(buttons, ui.button {
                    id = key, label = ctx.settings[key], icon = "lightbulb",
                    state = state == "ON" and "on" or state == "OFF" and "off" or "unknown",
                    action = {topic = device .. "/set", message = {state = "TOGGLE"}}
                })
            end
        end
        if #buttons == 0 then return ui.card {ui.text("Zigbee lights"), ui.text("No devices")} end
        return ui.card {ui.grid(buttons)}
    end
}
