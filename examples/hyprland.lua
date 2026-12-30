-- Complete hypr-canvas v1.2.0 setup for hyprland.lua (Hyprland 0.55+ Lua config).
-- Copy it, or paste the parts you want into your own config.
local bin = "~/.local/bin/hypr-canvas"
local mod = "SUPER"
local function canvas(args) return hl.dsp.exec_cmd(bin .. " " .. args) end

-- Start the daemon and load the plugin (zoom, warp, native touchpad gestures).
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

-- Camera navigation.
hl.bind(mod .. " + C",         canvas("center"))
hl.bind(mod .. " + R",         canvas("home"))
hl.bind(mod .. " + BackSpace", canvas("back"))
hl.bind(mod .. " + SHIFT + F", canvas("fit"))

-- Alignment and auto-arrange (ergonomic 3-key binds).
hl.bind(mod .. " + CTRL + A",  canvas("snap"))
hl.bind(mod .. " + ALT + R",   canvas("tidy row"))
hl.bind(mod .. " + CTRL + C",  canvas("tidy column"))
hl.bind(mod .. " + CTRL + G",  canvas("tidy grid"))
hl.bind(mod .. " + CTRL + D",  canvas("tidy pack"))
hl.bind(mod .. " + CTRL + H",  canvas("distribute h"))
hl.bind(mod .. " + CTRL + V",  canvas("distribute v"))

for _, dir in ipairs({ "left", "right", "up", "down" }) do
    hl.bind(mod .. " + " .. dir,                canvas("look " .. dir))
    hl.bind(mod .. " + CTRL + " .. dir,         canvas("pan " .. dir),  { repeating = true })
    hl.bind(mod .. " + ALT + SHIFT + " .. dir,  canvas("move " .. dir), { repeating = true })
end

-- Zoom (needs hypr-canvas.so; zooms towards the cursor by default).
hl.bind(mod .. " + equal",             canvas("zoom in"))
hl.bind(mod .. " + minus",             canvas("zoom out"))
hl.bind(mod .. " + ALT + 0",           canvas("zoom reset"))
hl.bind(mod .. " + CTRL + mouse_up",   canvas("zoom in"))
hl.bind(mod .. " + CTRL + mouse_down", canvas("zoom out"))

-- Continuous pan by dragging: Super+middle drag (mouse) or Super+Alt+left drag (touchpad/mouse).
hl.bind(mod .. " + mouse:274",       canvas("drag-start pan"),  { non_consuming = true })
hl.bind(mod .. " + mouse:274",       canvas("drag-end"),        { release = true, non_consuming = true })
hl.bind(mod .. " + ALT + mouse:272", canvas("drag-start pan"),  { non_consuming = true })
hl.bind(mod .. " + ALT + mouse:272", canvas("drag-end"),        { release = true, non_consuming = true })

-- Window drag stays Hyprland's own (bindm); hypr-canvas.so ends edge-drag natively on button release.
hl.bind(mod .. " + mouse:272", hl.dsp.window.drag(),        { mouse = true })
hl.bind(mod .. " + mouse:272", canvas("drag-start edge"),   { non_consuming = true })

-- Smooth continuous scroll pan in both axes.
-- Native touchpad gestures (4-finger pan, Super+3-finger pan, Super+Alt+2-finger pan,
-- Super+pinch 1:1 zoom, Super+Ctrl+2-finger zoom) work automatically when hypr-canvas.so is loaded.
for _, ev in ipairs({
    { "mouse_up",    "0 -70" },
    { "mouse_down",  "0 70" },
    { "mouse_left",  "-70 0" },
    { "mouse_right", "70 0" },
}) do
    hl.bind(mod .. " + ALT + " .. ev[1], canvas("pan-smooth " .. ev[2]))
end
