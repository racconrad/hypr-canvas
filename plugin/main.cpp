#include <hyprland/src/plugins/PluginAPI.hpp>
#include <hyprland/src/version.h>
#include <hyprland/src/event/EventBus.hpp>
#include <hyprland/src/render/Context.hpp>
#include <hyprland/src/render/Renderer.hpp>
#include <hyprland/src/render/pass/RendererHintsPassElement.hpp>
#include <hyprland/src/render/pass/SurfacePassElement.hpp>
#include <hyprland/src/desktop/state/ViewHitTester.hpp>
#include <hyprland/src/desktop/view/window/Window.hpp>
#include <hyprland/src/state/MonitorState.hpp>
#include <hyprland/src/desktop/state/FocusState.hpp>
#include <hyprland/src/desktop/state/WindowState.hpp>
#include <hyprland/src/desktop/view/WLSurface.hpp>
#include <hyprland/src/render/ElementRenderer.hpp>
#include <hyprland/src/managers/fullscreen/FullscreenController.hpp>
// mouseMove needs the drag origin, which the controller keeps private.
#define private public
#include <hyprland/src/layout/supplementary/DragController.hpp>
#undef private
#include <hyprland/src/desktop/view/window/WindowPresentation.hpp>
#include <hyprland/src/output/Monitor.hpp>
#include <hyprland/src/workspace/HLWorkspace.hpp>

#include <algorithm>
#include <chrono>
#include <cmath>
#include <optional>
#include <vector>

#include <dlfcn.h>
#include <lua.hpp>
#include <string>

static HANDLE PHANDLE = nullptr;

// One zoom per workspace, so a workspace switch never renders windows with the previous workspace's zoom.
// The factor eases from `from` to `to` over ANIM_MS, computed from the clock so every caller in a frame agrees.
struct SZoom {
    PHLWORKSPACEREF                       ws;
    float                                 from = 1.0f, to = 1.0f;
    Vector2D                              center = {0, 0};
    std::chrono::steady_clock::time_point start;
};
struct SView {
    float    factor;
    Vector2D center;
};
static std::vector<SZoom> g_zooms;

static constexpr float ANIM_MS = 260.0f;

static float progress(const SZoom& z) {
    const float ms = std::chrono::duration<float, std::milli>(std::chrono::steady_clock::now() - z.start).count();
    return std::clamp(ms / ANIM_MS, 0.0f, 1.0f);
}

static float factorOf(const SZoom& z) {
    const float t = progress(z);
    return z.from + (z.to - z.from) * (1.0f - std::pow(1.0f - t, 5.0f)); // ease-out quint, Hyprland's default feel
}

static bool settledAtOne(const SZoom& z) {
    return z.to == 1.0f && progress(z) >= 1.0f;
}

static bool animating() {
    return std::ranges::any_of(g_zooms, [](const SZoom& z) { return progress(z) < 1.0f; });
}

static std::optional<SView> zoomOf(const PHLWORKSPACE& ws) {
    std::erase_if(g_zooms, [](const SZoom& z) { return !z.ws || settledAtOne(z); });
    // A fullscreen or maximized window already fits the screen; scaling it would break that.
    if (ws && Fullscreen::controller()->hasFullscreen(ws))
        return std::nullopt;
    for (auto const& z : g_zooms) {
        if (z.ws.lock() != ws)
            continue;
        const float f = factorOf(z);
        return f == 1.0f ? std::nullopt : std::optional<SView>{{f, z.center}};
    }
    return std::nullopt;
}

static std::optional<SView> zoomOf(const PHLWINDOW& w) {
    return w && w->isFloating() ? zoomOf(w->m_workspace) : std::nullopt;
}

static std::optional<SView> focusedZoom() {
    auto mon = Desktop::focusState()->monitor();
    return mon ? zoomOf(mon->m_activeWorkspace) : std::nullopt;
}

static void setZoom(const PHLWORKSPACE& ws, float factor, const Vector2D& center) {
    if (!ws)
        return;
    const auto now = std::chrono::steady_clock::now();
    for (auto& z : g_zooms) {
        if (z.ws.lock() != ws)
            continue;
        if (z.to != factor) // the daemon re-sends the same zoom on workspace switches; do not restart the ease
            z = {ws, factorOf(z), factor, center, now};
        return;
    }
    if (factor != 1.0f)
        g_zooms.push_back({ws, 1.0f, factor, center, now});
}

static CHyprSignalListener g_renderStageListener;
static CFunctionHook* g_hookWindowAt = nullptr;
static CFunctionHook* g_hookWindowSurfaceAt = nullptr;
static CFunctionHook* g_hookSurfaceBox = nullptr;
static CFunctionHook* g_hookSurfaceOpaque = nullptr;
static CFunctionHook* g_hookDrawSurface = nullptr;
static CFunctionHook* g_hookVisible = nullptr;
static CFunctionHook* g_hookDamageWindow = nullptr;
static CFunctionHook* g_hookDragMove = nullptr;
static CFunctionHook* g_hookDamageSurface = nullptr;
static CFunctionHook* g_hookRenderMonitor = nullptr;

using FWindowAt = PHLWINDOW (*)(void* thisptr, const Vector2D& pos, uint16_t properties, PHLWINDOW ignoreWindow);
using FWindowSurfaceAt = SP<CWLSurfaceResource> (*)(void* thisptr, const Vector2D& pos, PHLWINDOW window, Vector2D& surfaceLocal);

static PHLWINDOW hkWindowAt(void* thisptr, const Vector2D& pos, uint16_t properties, PHLWINDOW ignoreWindow) {
    auto orig = (FWindowAt)g_hookWindowAt->m_original;
    if (auto z = focusedZoom()) {
        Vector2D invPos = z->center + (pos - z->center) / z->factor;
        auto w = orig(thisptr, invPos, properties, ignoreWindow);
        if (w && w->isFloating())
            return w;
        // A floating window is drawn scaled, so its unscaled box is a ghost hit area, not where it is.
        auto raw = orig(thisptr, pos, properties, ignoreWindow);
        return raw && raw->isFloating() ? nullptr : raw;
    }
    return orig(thisptr, pos, properties, ignoreWindow);
}

static SP<CWLSurfaceResource> hkWindowSurfaceAt(void* thisptr, const Vector2D& pos, PHLWINDOW window, Vector2D& surfaceLocal) {
    auto orig = (FWindowSurfaceAt)g_hookWindowSurfaceAt->m_original;
    if (auto z = zoomOf(window)) {
        Vector2D invPos = z->center + (pos - z->center) / z->factor;
        return orig(thisptr, invPos, window, surfaceLocal);
    }
    return orig(thisptr, pos, window, surfaceLocal);
}

using FSurfaceBox = std::optional<CBox> (*)(CSurfacePassElement* thisptr, Render::CRenderContext& ctx);
using FSurfaceOpaque = CRegion (*)(CSurfacePassElement* thisptr, Render::CRenderContext& ctx);

// Hyprland derives damage and occlusion from the unscaled box, which leaves a hole where the window used to be.
static std::optional<CBox> hkSurfaceBox(CSurfacePassElement* thisptr, Render::CRenderContext& ctx) {
    auto box = ((FSurfaceBox)g_hookSurfaceBox->m_original)(thisptr, ctx);
    if (auto z = box ? zoomOf(thisptr->m_data.pWindow) : std::nullopt) {
        box->x = z->center.x + (box->x - z->center.x) * z->factor;
        box->y = z->center.y + (box->y - z->center.y) * z->factor;
        box->w *= z->factor;
        box->h *= z->factor;
    }
    return box;
}

static CRegion hkSurfaceOpaque(CSurfacePassElement* thisptr, Render::CRenderContext& ctx) {
    if (zoomOf(thisptr->m_data.pWindow))
        return {};
    return ((FSurfaceOpaque)g_hookSurfaceOpaque->m_original)(thisptr, ctx);
}

using FDrawSurface = void (*)(void* thisptr, Render::CRenderContext& ctx, WP<CSurfacePassElement> element, const CRegion& damage);
using FVisible = bool (*)(void* thisptr, PHLMONITOR monitor);

// drawSurface clips the damage to the unscaled window box, which cuts off whatever the zoom moved onto the screen.
static void hkDrawSurface(void* thisptr, Render::CRenderContext& ctx, WP<CSurfacePassElement> element, const CRegion& damage) {
    auto orig = (FDrawSurface)g_hookDrawSurface->m_original;
    auto z    = element ? zoomOf(element->m_data.pWindow) : std::nullopt;
    if (!z)
        return orig(thisptr, ctx, element, damage);

    const CRegion saved = ctx.m_data.damage;
    ctx.m_data.damage.translate(-z->center).scale(1.0f / z->factor).translate(z->center);
    orig(thisptr, ctx, element, damage);
    ctx.m_data.damage = saved;
}

// A window outside the monitor before scaling can still be on it after scaling.
static bool hkVisibleOnMonitor(void* thisptr, PHLMONITOR monitor) {
    for (auto const& w : Desktop::windowState()->windows()) {
        if (!w || &w->presentation() != thisptr)
            continue;
        if (auto z = zoomOf(w); z && monitor) {
            CBox box = w->getFullWindowBoundingBox();
            box.x    = z->center.x + (box.x - z->center.x) * z->factor;
            box.y    = z->center.y + (box.y - z->center.y) * z->factor;
            box.w *= z->factor;
            box.h *= z->factor;
            return !box.intersection({monitor->m_position, monitor->m_size}).empty();
        }
        break;
    }
    return ((FVisible)g_hookVisible->m_original)(thisptr, monitor);
}

// Hyprland damages the unscaled window box, so moving or updating a zoomed window would leave ghosts in the scaled
// area. Whenever it damages a zoomed window, damage the box where that window is actually drawn too.
// These two also schedule the frame: a window whose unscaled boxes are off the monitor would otherwise never trigger a redraw.
using FDamageWindow  = void (*)(void* thisptr, PHLWINDOW window, bool forceFull);
using FDamageSurface = void (*)(void* thisptr, SP<CWLSurfaceResource> surface, double x, double y, double scale);

static void damageDrawn(const PHLWINDOW& w) {
    auto z = zoomOf(w);
    if (!z || !g_pHyprRenderer)
        return;
    const CBox b = w->getFullWindowBoundingBox();
    g_pHyprRenderer->damageBox(CBox{z->center.x + (b.x - z->center.x) * z->factor, z->center.y + (b.y - z->center.y) * z->factor, b.w * z->factor, b.h * z->factor});
}

static void hkDamageWindow(void* thisptr, PHLWINDOW window, bool forceFull) {
    ((FDamageWindow)g_hookDamageWindow->m_original)(thisptr, window, forceFull);
    if (window)
        damageDrawn(window);
}

static void hkDamageSurface(void* thisptr, SP<CWLSurfaceResource> surface, double x, double y, double scale) {
    ((FDamageSurface)g_hookDamageSurface->m_original)(thisptr, surface, x, y, scale);
    auto wls  = surface ? Desktop::View::CWLSurface::fromResource(surface) : nullptr;
    auto view = wls ? wls->view() : nullptr;
    if (auto w = view ? Desktop::View::CWindow::fromView(view) : nullptr)
        damageDrawn(w);
}

// Precise damage cannot cover every path that moves or redraws a zoomed window (popups, subsurfaces, decorations,
// damage inlined inside Hyprland, buffer age), and the leftovers are stale pixels that grim hides by re-rendering.
// Like Hyprland's own screen zoom, repaint every frame completely while a zoom is active.
using FRenderMonitor = void (*)(void* thisptr, PHLMONITOR monitor, bool commit);

static void hkRenderMonitor(void* thisptr, PHLMONITOR monitor, bool commit) {
    if (monitor && !g_zooms.empty())
        monitor->m_forceFullFrames = std::max(monitor->m_forceFullFrames, 1);
    ((FRenderMonitor)g_hookRenderMonitor->m_original)(thisptr, monitor, commit);
}

using FDragMove = void (*)(void* thisptr, const Vector2D& mousePos);

// Hyprland moves and resizes by the raw cursor delta; on a zoomed window that is `factor` times too small on screen.
static void hkDragMove(void* thisptr, const Vector2D& mousePos) {
    auto  orig = (FDragMove)g_hookDragMove->m_original;
    auto& drag = *(Layout::Supplementary::CDragStateController*)thisptr;
    auto  t    = drag.target();
    if (auto z = t ? zoomOf(t->window()) : std::nullopt)
        return orig(thisptr, drag.m_beginDragXY + (mousePos - drag.m_beginDragXY) / z->factor);
    orig(thisptr, mousePos);
}

static CFunctionHook* hookSymbol(const char* symbol, void* hook) {
    void* fn = dlsym(RTLD_DEFAULT, symbol);
    auto  h  = fn ? HyprlandAPI::createFunctionHook(PHANDLE, fn, hook) : nullptr;
    if (h)
        h->hook();
    return h;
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
        const Vector2D center = {luaL_checknumber(L, 2), luaL_checknumber(L, 3)};
        auto mon = Desktop::focusState()->monitor();
        if (mon)
            setZoom(mon->m_activeWorkspace, factor > 0.001 ? (float)factor : 1.0f, center);
        damageAllMonitors();
        return 0;
    });

    HyprlandAPI::addLuaFunction(PHANDLE, "canvas", "version", [](lua_State* L) -> int {
        lua_pushstring(L, "hypr-canvas-plugin 1.0.0 (" GIT_COMMIT_HASH ")");
        return 1;
    });

    // Least-invasive render scaling hook: use event bus render stages
    g_renderStageListener = Event::bus()->m_events.render.stage.listen([](const Event::SRenderStageEvent& e) {
        if (!e.context.has_value() || g_zooms.empty())
            return;

        if (e.stage == RENDER_PRE_WINDOW && animating())
            damageAllMonitors(); // keeps frames coming until the ease finishes

        auto& ctx = e.context->get();
        auto z = zoomOf(ctx.m_data.currentWindow.lock());
        if (!z)
            return;

        if (e.stage == RENDER_PRE_WINDOW) {
            CRendererHintsPassElement::SData hints;
            Render::SRenderModifData modif;
            modif.modifs.emplace_back(Render::SRenderModifData::RMOD_TYPE_SCALE, z->factor);
            modif.modifs.emplace_back(Render::SRenderModifData::RMOD_TYPE_TRANSLATE,
                                     Vector2D((1.0f - z->factor) * z->center.x,
                                              (1.0f - z->factor) * z->center.y));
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

    void* fnBox = dlsym(RTLD_DEFAULT, "_ZN19CSurfacePassElement11boundingBoxERN6Render14CRenderContextE");
    void* fnOpaque = dlsym(RTLD_DEFAULT, "_ZN19CSurfacePassElement12opaqueRegionERN6Render14CRenderContextE");

    if (fnBox) {
        g_hookSurfaceBox = HyprlandAPI::createFunctionHook(PHANDLE, fnBox, (void*)&hkSurfaceBox);
        if (g_hookSurfaceBox)
            g_hookSurfaceBox->hook();
    }

    if (fnOpaque) {
        g_hookSurfaceOpaque = HyprlandAPI::createFunctionHook(PHANDLE, fnOpaque, (void*)&hkSurfaceOpaque);
        if (g_hookSurfaceOpaque)
            g_hookSurfaceOpaque->hook();
    }

    void* fnDraw    = dlsym(RTLD_DEFAULT, "_ZN6Render16IElementRenderer11drawSurfaceERNS_14CRenderContextEN9Hyprutils6Memory12CWeakPointerI19CSurfacePassElementEERKNS3_4Math7CRegionE");
    void* fnVisible = dlsym(RTLD_DEFAULT, "_ZN7Desktop4View19CWindowPresentation16visibleOnMonitorEN9Hyprutils6Memory14CSharedPointerIN7Monitor8CMonitorEEE");

    if (fnDraw) {
        g_hookDrawSurface = HyprlandAPI::createFunctionHook(PHANDLE, fnDraw, (void*)&hkDrawSurface);
        if (g_hookDrawSurface)
            g_hookDrawSurface->hook();
    }

    if (fnVisible) {
        g_hookVisible = HyprlandAPI::createFunctionHook(PHANDLE, fnVisible, (void*)&hkVisibleOnMonitor);
        if (g_hookVisible)
            g_hookVisible->hook();
    }

    g_hookDamageWindow  = hookSymbol("_ZN6Render13IHyprRenderer12damageWindowEN9Hyprutils6Memory14CSharedPointerIN7Desktop4View7CWindowEEEb", (void*)&hkDamageWindow);
    g_hookDamageSurface = hookSymbol("_ZN6Render13IHyprRenderer13damageSurfaceEN9Hyprutils6Memory14CSharedPointerI18CWLSurfaceResourceEEddd", (void*)&hkDamageSurface);

    g_hookRenderMonitor = hookSymbol("_ZN6Render13IHyprRenderer13renderMonitorEN9Hyprutils6Memory14CSharedPointerIN7Monitor8CMonitorEEEb", (void*)&hkRenderMonitor);

    g_hookDragMove = hookSymbol("_ZN6Layout13Supplementary20CDragStateController9mouseMoveERKN9Hyprutils4Math8Vector2DE", (void*)&hkDragMove);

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
    for (auto* hook : {&g_hookSurfaceBox, &g_hookSurfaceOpaque, &g_hookDrawSurface, &g_hookVisible, &g_hookDamageWindow,
                       &g_hookDamageSurface, &g_hookDragMove, &g_hookRenderMonitor}) {
        if (*hook) {
            (*hook)->unhook();
            *hook = nullptr;
        }
    }
    g_renderStageListener.reset();
    g_zooms.clear();
}
