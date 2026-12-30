#include "state.hpp"

#include <hyprland/src/desktop/state/FocusState.hpp>
#include <hyprland/src/desktop/state/WindowState.hpp>
#include <hyprland/src/layout/target/Target.hpp>
#include <hyprland/src/output/Monitor.hpp>
#include <hyprland/src/version.h>

#include <lua.hpp>
#include <stdexcept>

namespace CanvasPlugin {
HANDLE g_handle = nullptr;
}

using namespace CanvasPlugin;

APICALL EXPORT std::string PLUGIN_API_VERSION() {
    return HYPRLAND_API_VERSION;
}

APICALL EXPORT PLUGIN_DESCRIPTION_INFO PLUGIN_INIT(HANDLE handle) {
    g_handle = handle;

    const std::string clientHash = __hyprland_api_get_client_hash();
    const char*       serverHash = __hyprland_api_get_hash();
    if (!serverHash || clientHash != serverHash) {
        throw std::runtime_error("hypr-canvas: Hyprland version hash mismatch: built against " +
                                 clientHash + ", compositor is " + (serverHash ? serverHash : "null") +
                                 ". Restart Hyprland if it was updated after login, otherwise run: hyprpm update");
    }

    // hl.plugin.canvas.zoom(factor, cx, cy [, instant])
    HyprlandAPI::addLuaFunction(g_handle, "canvas", "zoom", [](lua_State* L) -> int {
        const double   factor  = luaL_checknumber(L, 1);
        const Vector2D center  = {luaL_checknumber(L, 2), luaL_checknumber(L, 3)};
        const bool     instant = lua_gettop(L) >= 4 && lua_toboolean(L, 4);
        auto           mon     = Desktop::focusState()->monitor();
        if (mon)
            setZoom(mon->m_activeWorkspace, factor > 0.001 ? static_cast<float>(factor) : 1.0f, center, instant);
        damageAllMonitors();
        return 0;
    });

    HyprlandAPI::addLuaFunction(g_handle, "canvas", "version", [](lua_State* L) -> int {
        lua_pushstring(L, "hypr-canvas-plugin 1.2.0 (" GIT_COMMIT_HASH ")");
        return 1;
    });

    // hl.plugin.canvas.warp(addr, x, y, ...): move floating windows immediately without restarting spring animations.
    HyprlandAPI::addLuaFunction(g_handle, "canvas", "warp", [](lua_State* L) -> int {
        const int nargs = lua_gettop(L);
        bool      moved = false;
        for (int i = 1; i + 2 <= nargs; i += 3) {
            const char*  addrStr = luaL_checkstring(L, i);
            const double x       = luaL_checknumber(L, i + 1);
            const double y       = luaL_checknumber(L, i + 2);
            uintptr_t    target  = 0;
            try {
                target = std::stoull(addrStr, nullptr, 16);
            } catch (...) {
                continue;
            }
            for (auto const& w : Desktop::windowState()->windows()) {
                if (!w || reinterpret_cast<uintptr_t>(w.get()) != target || !w->isFloating())
                    continue;
                if (auto t = w->layoutTarget()) {
                    CBox box = t->position();
                    box.x    = x;
                    box.y    = y;
                    t->setPositionGlobal(box, Layout::TARGET_UPDATE_NO_CLIENT_CONFIGURE);
                    t->warpPositionSize();
                    t->damageEntire();
                    moved = true;
                }
                break;
            }
        }
        if (moved)
            damageAllMonitors();
        return 0;
    });

    HyprlandAPI::addLuaFunction(g_handle, "canvas", "drag_watch", [](lua_State* L) -> int {
        setDragWatch(lua_toboolean(L, 1) != 0);
        return 0;
    });

    // hl.plugin.canvas.config(zoom_ms, tp_speed, tp_zoom_speed, tp_invert, tp_pinch, tp_swipe_fingers)
    HyprlandAPI::addLuaFunction(g_handle, "canvas", "config", [](lua_State* L) -> int {
        setZoomAnimMs(static_cast<float>(luaL_checknumber(L, 1)));
        setTouchpadConfig(
            luaL_checknumber(L, 2),
            luaL_checknumber(L, 3),
            lua_toboolean(L, 4) != 0,
            lua_toboolean(L, 5) != 0,
            static_cast<int>(luaL_checkinteger(L, 6))
        );
        return 0;
    });

    initInputListeners();
    initRenderHooks();

    return {"hypr-canvas-plugin", "Canvas zoom rendering, warp, and touchpad input plugin for hypr-canvas", "hypr-canvas", "1.2.0"};
}

APICALL EXPORT void PLUGIN_EXIT() {
    exitInputListeners();
    exitRenderHooks();
}
