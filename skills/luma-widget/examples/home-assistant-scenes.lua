-- Up to three Home Assistant scenes, each behind a picture of your choice. Save the pictures in
-- Home Assistant as config/www/luma/scene-1.jpg to scene-3.jpg, square and about 320 pixels wide.
-- Everyone on your network can open files in www. Enter the server address and a long-lived
-- access token under Configure, never here. A scene without a picture is a button with an icon.
-- Preview with home-assistant-scenes.json. The preview names the pictures and does not load them.
local function scenes(ctx)
    local list = {}
    for i = 1, 3 do
        local entity, name = ctx.settings["scene" .. i], ctx.settings["name" .. i]
        if entity and entity ~= "" then
            table.insert(list, {picture = "scene" .. i, file = i, entity = entity,
                name = name and name ~= "" and name or entity})
        end
    end
    return list
end
return {
    name = "Scenes", size = {3, 2}, refresh = 3600,
    connection = {server = "lan", token = "bearer"},
    settings = {
        {key="scene1", type="text", label="Scene 1", default="scene.movie_night"},
        {key="name1", type="text", label="Name 1", default="Movie night"},
        {key="scene2", type="text", label="Scene 2", default="scene.reading"},
        {key="name2", type="text", label="Name 2", default="Reading"},
        {key="scene3", type="text", label="Scene 3", default="scene.good_night"},
        {key="name3", type="text", label="Name 3", default="Good night"}
    },
    requests = function(ctx)
        local result = {}
        for _, scene in ipairs(scenes(ctx)) do
            result[scene.picture] = {
                path = "/local/luma/scene-" .. scene.file .. ".jpg", image = true, refresh = 86400
            }
        end
        return result
    end,
    render = function(ctx)
        local buttons = {}
        for _, scene in ipairs(scenes(ctx)) do
            table.insert(buttons, ui.button {
                id = scene.picture, label = scene.name, icon = "lightbulb", image = scene.picture,
                action = {path = "/api/services/scene/turn_on", body = {entity_id = scene.entity}}
            })
        end
        if #buttons == 0 then return ui.card {ui.text("Add a scene under Configure")} end
        return ui.card {ui.grid(buttons)}
    end
}
