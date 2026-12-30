#pragma once

#include <hyprland/src/plugins/PluginAPI.hpp>
#include <hyprland/src/desktop/view/window/Window.hpp>
#include <hyprland/src/workspace/HLWorkspace.hpp>

#include <optional>
#include <string>

namespace CanvasPlugin {

extern HANDLE g_handle;

struct SView {
    float    factor;
    Vector2D center;
};

// Zoom state and render/hit-testing hooks (render.cpp).
void                 setZoomAnimMs(float ms);
void                 setZoom(const PHLWORKSPACE& ws, float factor, const Vector2D& center, bool instant = false);
std::optional<SView> zoomOf(const PHLWORKSPACE& ws);
std::optional<SView> zoomOf(const PHLWINDOW& w);
std::optional<SView> focusedZoom();
void                 damageAllMonitors();
void                 initRenderHooks();
void                 exitRenderHooks();

// Pointer release and continuous touchpad gesture listeners (input.cpp).
void setDragWatch(bool active);
void setTouchpadConfig(double speed, double zoomSpeed, bool invert, bool pinch, int swipeFingers);
void initInputListeners();
void exitInputListeners();

} // namespace CanvasPlugin
