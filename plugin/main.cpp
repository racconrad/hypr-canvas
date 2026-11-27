#include <hyprland/src/plugins/PluginAPI.hpp>
#include <hyprland/src/version.h>
#include <hyprland/src/event/EventBus.hpp>
#include <hyprland/src/render/Context.hpp>
#include <hyprland/src/render/Renderer.hpp>
#include <hyprland/src/render/pass/RendererHintsPassElement.hpp>
#include <hyprland/src/desktop/state/ViewHitTester.hpp>
#include <hyprland/src/desktop/view/window/Window.hpp>
#include <hyprland/src/state/MonitorState.hpp>

#include <dlfcn.h>
#include <lauxlib.h>
#include <lua.h>
#include <string>

static HANDLE PHANDLE = nullptr;

static float g_zoomFactor = 1.0f;
static Vector2D g_zoomCenter = {0, 0};

static CHyprSignalListener g_renderStageListener;
static CFunctionHook* g_hookWindowAt = nullptr;
static CFunctionHook* g_hookWindowSurfaceAt = nullptr;

using FWindowAt = PHLWINDOW (*)(void* thisptr, const Vector2D& pos, uint16_t properties, PHLWINDOW ignoreWindow);
using FWindowSurfaceAt = SP<CWLSurfaceResource> (*)(void* thisptr, const Vector2D& pos, PHLWINDOW window, Vector2D& surfaceLocal);

static PHLWINDOW hkWindowAt(void* thisptr, const Vector2D& pos, uint16_t properties, PHLWINDOW ignoreWindow) {
    auto orig = (FWindowAt)g_hookWindowAt->m_original;
    if (g_zoomFactor != 1.0f && g_zoomFactor > 0.001f) {
        Vector2D invPos = g_zoomCenter + (pos - g_zoomCenter) / g_zoomFactor;
        auto w = orig(thisptr, invPos, properties, ignoreWindow);
        if (w && w->isFloating())
            return w;
    }
    return orig(thisptr, pos, properties, ignoreWindow);
}

static SP<CWLSurfaceResource> hkWindowSurfaceAt(void* thisptr, const Vector2D& pos, PHLWINDOW window, Vector2D& surfaceLocal) {
    auto orig = (FWindowSurfaceAt)g_hookWindowSurfaceAt->m_original;
    if (g_zoomFactor != 1.0f && g_zoomFactor > 0.001f && window && window->isFloating()) {
        Vector2D invPos = g_zoomCenter + (pos - g_zoomCenter) / g_zoomFactor;
        return orig(thisptr, invPos, window, surfaceLocal);
    }
    return orig(thisptr, pos, window, surfaceLocal);
}

static void damageAllMonitors() {
    if (!g_pHyprRenderer || !State::monitorState())
        return;
    for (auto const& m : State::monitorState()->monitors()) {
        if (m)
            g_pHyprRenderer->damageMonitor(m);
    }
}

APICALL EXPORT std::string PLUGIN_API_VERSION() {
    return HYPRLAND_API_VERSION;
}

APICALL EXPORT PLUGIN_DESCRIPTION_INFO PLUGIN_INIT(HANDLE handle) {
    PHANDLE = handle;

    // Refuse to load if the compositor hash differs from the one built against
    const std::string clientHash = __hyprland_api_get_client_hash();
    const char* serverHash = __hyprland_api_get_hash();
    if (!serverHash || clientHash != serverHash) {
        throw std::runtime_error("hypr-canvas: Hyprland version hash mismatch: built against " +
                                 clientHash + ", compositor is " + (serverHash ? serverHash : "null") +
                                 ". Restart Hyprland if it was updated after login, otherwise run: hyprpm update");
    }

    // hl.plugin.canvas.zoom(factor, cx, cy): Hyprland 0.57 evaluates /dispatch as Lua, so plugin dispatchers are unreachable
    HyprlandAPI::addLuaFunction(PHANDLE, "canvas", "zoom", [](lua_State* L) -> int {
        const double factor = luaL_checknumber(L, 1);
        g_zoomFactor = factor > 0.001 ? (float)factor : 1.0f;
        g_zoomCenter = {luaL_checknumber(L, 2), luaL_checknumber(L, 3)};
        damageAllMonitors();
        return 0;
    });

    HyprlandAPI::addLuaFunction(PHANDLE, "canvas", "version", [](lua_State* L) -> int {
        lua_pushstring(L, "hypr-canvas-plugin 1.0.0 (" GIT_COMMIT_HASH ")");
        return 1;
    });

    // Least-invasive render scaling hook: use event bus render stages
    g_renderStageListener = Event::bus()->m_events.render.stage.listen([](const Event::SRenderStageEvent& e) {
        if (!e.context.has_value() || g_zoomFactor == 1.0f)
            return;

        auto& ctx = e.context->get();
        if (!ctx.m_data.currentWindow || !ctx.m_data.currentWindow->isFloating())
            return;

        if (e.stage == RENDER_PRE_WINDOW) {
            CRendererHintsPassElement::SData hints;
            Render::SRenderModifData modif;
            modif.modifs.emplace_back(Render::SRenderModifData::RMOD_TYPE_SCALE, g_zoomFactor);
            modif.modifs.emplace_back(Render::SRenderModifData::RMOD_TYPE_TRANSLATE,
                                     Vector2D((1.0f - g_zoomFactor) * g_zoomCenter.x,
                                              (1.0f - g_zoomFactor) * g_zoomCenter.y));
            hints.renderModif = modif;
            ctx.m_pass.add(makeUnique<CRendererHintsPassElement>(hints));
        } else if (e.stage == RENDER_POST_WINDOW) {
            CRendererHintsPassElement::SData hints;
            Render::SRenderModifData resetModif;
            hints.renderModif = resetModif;
            ctx.m_pass.add(makeUnique<CRendererHintsPassElement>(hints));
        }
    });

    // Pointer hit-testing hooks on Desktop::CViewHitTester
    void* fnWindowAt = dlsym(RTLD_DEFAULT, "_ZNK7Desktop14CViewHitTester8windowAtERKN9Hyprutils4Math8Vector2DEtNS1_6Memory14CSharedPointerINS_4View7CWindowEEE");
    void* fnWindowSurfaceAt = dlsym(RTLD_DEFAULT, "_ZNK7Desktop14CViewHitTester15windowSurfaceAtERKN9Hyprutils4Math8Vector2DENS1_6Memory14CSharedPointerINS_4View7CWindowEEERS3_");

    if (fnWindowAt) {
        g_hookWindowAt = HyprlandAPI::createFunctionHook(PHANDLE, fnWindowAt, (void*)&hkWindowAt);
        if (g_hookWindowAt)
            g_hookWindowAt->hook();
    }

    if (fnWindowSurfaceAt) {
        g_hookWindowSurfaceAt = HyprlandAPI::createFunctionHook(PHANDLE, fnWindowSurfaceAt, (void*)&hkWindowSurfaceAt);
        if (g_hookWindowSurfaceAt)
            g_hookWindowSurfaceAt->hook();
    }

    return {"hypr-canvas-plugin", "Canvas zoom rendering and hit-testing plugin for hypr-canvas", "hypr-canvas", "1.0.0"};
}

APICALL EXPORT void PLUGIN_EXIT() {
    if (g_hookWindowAt) {
        g_hookWindowAt->unhook();
        g_hookWindowAt = nullptr;
    }
    if (g_hookWindowSurfaceAt) {
        g_hookWindowSurfaceAt->unhook();
        g_hookWindowSurfaceAt = nullptr;
    }
    g_renderStageListener.reset();
}
