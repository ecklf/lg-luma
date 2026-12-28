-- One Home Assistant sensor. Create a long-lived access token in your Home Assistant
-- profile, then enter the server address and token on the TV. Never put them here.
-- Preview with home-assistant.json.
return {
    sdk = 2, name = "Home Assistant", sizes = {{1, 1}, {2, 1}}, refresh = 300,
    connection = {server = "lan", token = "bearer"},
    settings = {
        {key="entity", type="text", label="Entity ID", default="sensor.outdoor_temperature"}
    },
    requests = function(ctx)
        return {sensor = {path = "/api/states/" .. ctx.settings.entity}}
    end,
    render = function(ctx)
        local sensor = ctx.feeds.sensor
        if type(sensor) ~= "table" or type(sensor.state) ~= "string" then
            return ui.card {ui.text("Home Assistant"), ui.text("No reading yet")}
        end
        local info = type(sensor.attributes) == "table" and sensor.attributes or {}
        local name, unit = info.friendly_name, info.unit_of_measurement
        if type(name) ~= "string" or name == "" or #name > 96 then name = ctx.settings.entity end
        local value = sensor.state
        if type(unit) == "string" then value = value .. " " .. unit end
        return ui.card {ui.text(name), ui.number(value)}
    end
}
