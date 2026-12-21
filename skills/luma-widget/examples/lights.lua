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
        local rows = {ui.text(fresh and "Lights" or "Lights · stale")}
        for _, light in ipairs(lights) do
            if light.id == "living_room" or light.id == "kitchen" then
                local on = light.state == "on"
                local known = on or light.state == "off"
                local action = fresh and known and (light.id .. (on and "_off" or "_on")) or nil
                table.insert(rows, ui.item(light.label .. " · " .. (known and light.state or "?"), {
                    id=light.id, action=action
                }))
            end
        end
        if #rows == 1 then table.insert(rows, ui.text("No lights")) end
        return ui.card(rows)
    end
}
