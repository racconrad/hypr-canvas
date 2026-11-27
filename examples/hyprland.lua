-- Complete hypr-canvas setup for hyprland.lua (Hyprland 0.55+ Lua config).
-- Copy it, or paste the parts you want into your own config.
local bin = "~/.local/bin/hypr-canvas"
local mod = "SUPER"
local function canvas(args) return hl.dsp.exec_cmd(bin .. " " .. args) end

-- Start the daemon and load the zoom plugin (installed with hyprpm).
hl.on("hyprland.start", function()
    hl.exec_cmd(bin .. " daemon")
    hl.exec_cmd("hyprpm reload -n")
end)

-- The canvas only moves floating windows.
hl.window_rule({
    name  = "float-all-for-canvas",
    match = { class = ".*" },
    float = true,
})

-- Navigate: focus the nearest window, pan the camera, move the focused window.
hl.bind(mod .. " + C",         canvas("center"))
hl.bind(mod .. " + R",         canvas("home"))
hl.bind(mod .. " + BackSpace", canvas("back"))

for _, dir in ipairs({ "left", "right", "up", "down" }) do
    hl.bind(mod .. " + " .. dir,         canvas("look " .. dir))
    hl.bind(mod .. " + ALT + " .. dir,   canvas("pan " .. dir),  { repeating = true })
    hl.bind(mod .. " + SHIFT + " .. dir, canvas("move " .. dir), { repeating = true })
end

-- Zoom (needs the plugin).
hl.bind(mod .. " + equal", canvas("zoom in"))
hl.bind(mod .. " + minus", canvas("zoom out"))
hl.bind(mod .. " + 0",     canvas("zoom reset"))
hl.bind(mod .. " + CTRL + mouse_up",   canvas("zoom in"))
hl.bind(mod .. " + CTRL + mouse_down", canvas("zoom out"))

-- Mouse: drag the empty desktop, or push the canvas with a dragged window.
-- Window dragging itself stays Hyprland's own: hl.bind(mod .. " + mouse:272", hl.dsp.window.drag(), { mouse = true })
hl.bind(mod .. " + ALT + mouse:272", canvas("drag-start pan"),  { non_consuming = true })
hl.bind(mod .. " + ALT + mouse:272", canvas("drag-end"),        { release = true, non_consuming = true })
hl.bind(mod .. " + mouse:272",       canvas("drag-start edge"), { non_consuming = true })
hl.bind(mod .. " + mouse:272",       canvas("drag-end"),        { release = true, non_consuming = true })

-- Scroll pans the camera. With natural scrolling libinput already inverts the events.
for _, ev in ipairs({ { "mouse_up", "up" }, { "mouse_down", "down" }, { "mouse_left", "left" }, { "mouse_right", "right" } }) do
    hl.bind(mod .. " + ALT + " .. ev[1], canvas("pan " .. ev[2] .. " 80"))
end
