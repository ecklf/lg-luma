-- Supply a status GET separately. Bind living_room_on, living_room_off,
-- kitchen_on and kitchen_off to owner-approved actions in the editor.
return {
    name = "Lights", size = {2, 1}, refresh = 60,
    render = function(ctx)
        local lights = ctx.data.lights
        assert(type(lights) == "table")
        -- Preview has no live refresh metadata. A live bridge must report a
        -- recent observation, not just serve an old snapshot successfully.
        local status = ctx.status.data
        local stamp = ctx.data.updatedAtMs
        local fresh = not status or (not status.stale and type(stamp) == "number"
            and stamp >= (ctx.time.unix - 300) * 1000 and stamp <= (ctx.time.unix + 60) * 1000)
        local buttons = {}
        for _, light in ipairs(lights) do
            if light.id == "living_room" or light.id == "kitchen" then
                local on = light.state == "on"
                local known = fresh and (on or light.state == "off")
                table.insert(buttons, ui.button {
                    id = light.id, label = light.label, icon = "lightbulb",
                    state = known and light.state or "unknown",
                    action = light.id .. (on and "_off" or "_on")
                })
            end
        end
        if #buttons == 0 then return ui.card {ui.text("Lights"), ui.text("No lights")} end
        return ui.card {ui.grid(buttons)}
    end
}
