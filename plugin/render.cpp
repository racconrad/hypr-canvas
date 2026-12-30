#include "state.hpp"

#include <hyprland/src/desktop/state/FocusState.hpp>
#include <hyprland/src/desktop/state/ViewHitTester.hpp>
#include <hyprland/src/desktop/state/WindowState.hpp>
#include <hyprland/src/desktop/view/WLSurface.hpp>
#include <hyprland/src/desktop/view/window/WindowPresentation.hpp>
#include <hyprland/src/event/EventBus.hpp>
#include <hyprland/src/managers/fullscreen/FullscreenController.hpp>
#include <hyprland/src/output/Monitor.hpp>
#include <hyprland/src/render/Context.hpp>
#include <hyprland/src/render/ElementRenderer.hpp>
#include <hyprland/src/render/Renderer.hpp>
#include <hyprland/src/render/pass/RendererHintsPassElement.hpp>
#include <hyprland/src/render/pass/SurfacePassElement.hpp>
#include <hyprland/src/state/MonitorState.hpp>
// mouseMove needs the drag origin, which the controller keeps private.
#define private public
#include <hyprland/src/layout/supplementary/DragController.hpp>
#undef private

#include <algorithm>
#include <chrono>
#include <cmath>
#include <dlfcn.h>
#include <vector>

namespace CanvasPlugin {

struct SZoom {
    PHLWORKSPACEREF                       ws;
    float                                 from = 1.0f, to = 1.0f;
    Vector2D                              center = {0, 0};
    std::chrono::steady_clock::time_point start;
};

static std::vector<SZoom>  g_zooms;
static float               g_animMs = 260.0f;
static CHyprSignalListener g_renderStageListener;

void setZoomAnimMs(float ms) {
    g_animMs = std::clamp(ms, 0.0f, 1000.0f);
}

static CFunctionHook* g_hookWindowAt        = nullptr;
static CFunctionHook* g_hookWindowSurfaceAt = nullptr;
static CFunctionHook* g_hookSurfaceBox      = nullptr;
static CFunctionHook* g_hookSurfaceOpaque   = nullptr;
static CFunctionHook* g_hookDrawSurface     = nullptr;
static CFunctionHook* g_hookVisible         = nullptr;
static CFunctionHook* g_hookDamageWindow    = nullptr;
static CFunctionHook* g_hookDamageSurface   = nullptr;
static CFunctionHook* g_hookRenderMonitor   = nullptr;
static CFunctionHook* g_hookDragMove        = nullptr;

static float progress(const SZoom& z) {
    if (g_animMs <= 1.0f)
        return 1.0f;
    const float ms = std::chrono::duration<float, std::milli>(std::chrono::steady_clock::now() - z.start).count();
    return std::clamp(ms / g_animMs, 0.0f, 1.0f);
}

static float factorOf(const SZoom& z) {
    const float t = progress(z);
    return z.from + (z.to - z.from) * (1.0f - std::pow(1.0f - t, 5.0f));
}

static bool settledAtOne(const SZoom& z) {
    return z.to == 1.0f && progress(z) >= 1.0f;
}

static bool animating() {
    return std::ranges::any_of(g_zooms, [](const SZoom& z) { return progress(z) < 1.0f; });
}

std::optional<SView> zoomOf(const PHLWORKSPACE& ws) {
    std::erase_if(g_zooms, [](const SZoom& z) { return !z.ws || settledAtOne(z); });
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

std::optional<SView> zoomOf(const PHLWINDOW& w) {
    return w && w->isFloating() ? zoomOf(w->m_workspace) : std::nullopt;
}

std::optional<SView> focusedZoom() {
    auto mon = Desktop::focusState()->monitor();
    return mon ? zoomOf(mon->m_activeWorkspace) : std::nullopt;
}

void setZoom(const PHLWORKSPACE& ws, float factor, const Vector2D& center, bool instant) {
    if (!ws)
        return;
    const auto now  = std::chrono::steady_clock::now();
    const auto done = now - std::chrono::milliseconds(static_cast<int>(g_animMs) + 1);
    for (auto& z : g_zooms) {
        if (z.ws.lock() != ws)
            continue;
        if (instant) {
            z = {ws, factor, factor, center, done};
        } else if (z.to != factor) {
            z = {ws, factorOf(z), factor, center, now};
        }
        return;
    }
    if (factor != 1.0f)
        g_zooms.push_back({ws, instant ? factor : 1.0f, factor, center, instant ? done : now});
}

void damageAllMonitors() {
    if (!g_pHyprRenderer || !State::monitorState())
        return;
    for (auto const& m : State::monitorState()->monitors()) {
        if (m)
            g_pHyprRenderer->damageMonitor(m);
    }
}

using FWindowAt        = PHLWINDOW (*)(void*, const Vector2D&, uint16_t, PHLWINDOW);
using FWindowSurfaceAt = SP<CWLSurfaceResource> (*)(void*, const Vector2D&, PHLWINDOW, Vector2D&);
using FSurfaceBox      = std::optional<CBox> (*)(CSurfacePassElement*, Render::CRenderContext&);
using FSurfaceOpaque   = CRegion (*)(CSurfacePassElement*, Render::CRenderContext&);
using FDrawSurface     = void (*)(void*, Render::CRenderContext&, WP<CSurfacePassElement>, const CRegion&);
using FVisible         = bool (*)(void*, PHLMONITOR);
using FDamageWindow    = void (*)(void*, PHLWINDOW, bool);
using FDamageSurface   = void (*)(void*, SP<CWLSurfaceResource>, double, double, double);
using FRenderMonitor   = void (*)(void*, PHLMONITOR, bool);
using FDragMove        = void (*)(void*, const Vector2D&);

static PHLWINDOW hkWindowAt(void* thisptr, const Vector2D& pos, uint16_t props, PHLWINDOW ignore) {
    auto orig = reinterpret_cast<FWindowAt>(g_hookWindowAt->m_original);
    if (auto z = focusedZoom()) {
        auto w = orig(thisptr, z->center + (pos - z->center) / z->factor, props, ignore);
        if (w && w->isFloating())
            return w;
        auto raw = orig(thisptr, pos, props, ignore);
        return raw && raw->isFloating() ? nullptr : raw;
    }
    return orig(thisptr, pos, props, ignore);
}

static SP<CWLSurfaceResource> hkWindowSurfaceAt(void* thisptr, const Vector2D& pos, PHLWINDOW win, Vector2D& local) {
    auto orig = reinterpret_cast<FWindowSurfaceAt>(g_hookWindowSurfaceAt->m_original);
    if (auto z = zoomOf(win))
        return orig(thisptr, z->center + (pos - z->center) / z->factor, win, local);
    return orig(thisptr, pos, win, local);
}

static std::optional<CBox> hkSurfaceBox(CSurfacePassElement* thisptr, Render::CRenderContext& ctx) {
    auto box = reinterpret_cast<FSurfaceBox>(g_hookSurfaceBox->m_original)(thisptr, ctx);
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
    return reinterpret_cast<FSurfaceOpaque>(g_hookSurfaceOpaque->m_original)(thisptr, ctx);
}

static void hkDrawSurface(void* thisptr, Render::CRenderContext& ctx, WP<CSurfacePassElement> el, const CRegion& dmg) {
    auto orig = reinterpret_cast<FDrawSurface>(g_hookDrawSurface->m_original);
    auto z    = el ? zoomOf(el->m_data.pWindow) : std::nullopt;
    if (!z)
        return orig(thisptr, ctx, el, dmg);
    const CRegion saved = ctx.m_data.damage;
    ctx.m_data.damage.translate(-z->center).scale(1.0f / z->factor).translate(z->center);
    orig(thisptr, ctx, el, dmg);
    ctx.m_data.damage = saved;
}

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
    return reinterpret_cast<FVisible>(g_hookVisible->m_original)(thisptr, monitor);
}

static void damageDrawn(const PHLWINDOW& w) {
    auto z = zoomOf(w);
    if (!z || !g_pHyprRenderer)
        return;
    const CBox b = w->getFullWindowBoundingBox();
    g_pHyprRenderer->damageBox(CBox{
        z->center.x + (b.x - z->center.x) * z->factor,
        z->center.y + (b.y - z->center.y) * z->factor,
        b.w * z->factor,
        b.h * z->factor,
    });
}

static void hkDamageWindow(void* thisptr, PHLWINDOW w, bool forceFull) {
    reinterpret_cast<FDamageWindow>(g_hookDamageWindow->m_original)(thisptr, w, forceFull);
    if (w)
        damageDrawn(w);
}

static void hkDamageSurface(void* thisptr, SP<CWLSurfaceResource> surface, double x, double y, double scale) {
    reinterpret_cast<FDamageSurface>(g_hookDamageSurface->m_original)(thisptr, surface, x, y, scale);
    auto wls  = surface ? Desktop::View::CWLSurface::fromResource(surface) : nullptr;
    auto view = wls ? wls->view() : nullptr;
    if (auto w = view ? Desktop::View::CWindow::fromView(view) : nullptr)
        damageDrawn(w);
}

static void hkRenderMonitor(void* thisptr, PHLMONITOR monitor, bool commit) {
    if (monitor && !g_zooms.empty())
        monitor->m_forceFullFrames = std::max(monitor->m_forceFullFrames, 1);
    reinterpret_cast<FRenderMonitor>(g_hookRenderMonitor->m_original)(thisptr, monitor, commit);
}

static void hkDragMove(void* thisptr, const Vector2D& mousePos) {
    auto  orig = reinterpret_cast<FDragMove>(g_hookDragMove->m_original);
    auto& drag = *reinterpret_cast<Layout::Supplementary::CDragStateController*>(thisptr);
    auto  t    = drag.target();
    if (auto z = t ? zoomOf(t->window()) : std::nullopt)
        return orig(thisptr, drag.m_beginDragXY + (mousePos - drag.m_beginDragXY) / z->factor);
    orig(thisptr, mousePos);
}

static CFunctionHook* hookSymbol(const char* symbol, void* hook) {
    void* fn = dlsym(RTLD_DEFAULT, symbol);
    auto  h  = fn ? HyprlandAPI::createFunctionHook(g_handle, fn, hook) : nullptr;
    if (h)
        h->hook();
    return h;
}

void initRenderHooks() {
    g_renderStageListener = Event::bus()->m_events.render.stage.listen([](const Event::SRenderStageEvent& e) {
        if (!e.context.has_value() || g_zooms.empty())
            return;
        if (e.stage == RENDER_PRE_WINDOW && animating())
            damageAllMonitors();
        auto& ctx = e.context->get();
        auto  z   = zoomOf(ctx.m_data.currentWindow.lock());
        if (!z)
            return;
        if (e.stage == RENDER_PRE_WINDOW) {
            CRendererHintsPassElement::SData hints;
            Render::SRenderModifData         modif;
            modif.modifs.emplace_back(Render::SRenderModifData::RMOD_TYPE_SCALE, z->factor);
            modif.modifs.emplace_back(Render::SRenderModifData::RMOD_TYPE_TRANSLATE,
                                      Vector2D((1.0f - z->factor) * z->center.x, (1.0f - z->factor) * z->center.y));
            hints.renderModif = modif;
            ctx.m_pass.add(makeUnique<CRendererHintsPassElement>(hints));
        } else if (e.stage == RENDER_POST_WINDOW) {
            CRendererHintsPassElement::SData hints;
            hints.renderModif = Render::SRenderModifData{};
            ctx.m_pass.add(makeUnique<CRendererHintsPassElement>(hints));
        }
    });

    g_hookWindowAt        = hookSymbol("_ZNK7Desktop14CViewHitTester8windowAtERKN9Hyprutils4Math8Vector2DEtNS1_6Memory14CSharedPointerINS_4View7CWindowEEE", (void*)&hkWindowAt);
    g_hookWindowSurfaceAt = hookSymbol("_ZNK7Desktop14CViewHitTester15windowSurfaceAtERKN9Hyprutils4Math8Vector2DENS1_6Memory14CSharedPointerINS_4View7CWindowEEERS3_", (void*)&hkWindowSurfaceAt);
    g_hookSurfaceBox      = hookSymbol("_ZN19CSurfacePassElement11boundingBoxERN6Render14CRenderContextE", (void*)&hkSurfaceBox);
    g_hookSurfaceOpaque   = hookSymbol("_ZN19CSurfacePassElement12opaqueRegionERN6Render14CRenderContextE", (void*)&hkSurfaceOpaque);
    g_hookDrawSurface     = hookSymbol("_ZN6Render16IElementRenderer11drawSurfaceERNS_14CRenderContextEN9Hyprutils6Memory12CWeakPointerI19CSurfacePassElementEERKNS3_4Math7CRegionE", (void*)&hkDrawSurface);
    g_hookVisible         = hookSymbol("_ZN7Desktop4View19CWindowPresentation16visibleOnMonitorEN9Hyprutils6Memory14CSharedPointerIN7Monitor8CMonitorEEE", (void*)&hkVisibleOnMonitor);
    g_hookDamageWindow    = hookSymbol("_ZN6Render13IHyprRenderer12damageWindowEN9Hyprutils6Memory14CSharedPointerIN7Desktop4View7CWindowEEEb", (void*)&hkDamageWindow);
    g_hookDamageSurface   = hookSymbol("_ZN6Render13IHyprRenderer13damageSurfaceEN9Hyprutils6Memory14CSharedPointerI18CWLSurfaceResourceEEddd", (void*)&hkDamageSurface);
    g_hookRenderMonitor   = hookSymbol("_ZN6Render13IHyprRenderer13renderMonitorEN9Hyprutils6Memory14CSharedPointerIN7Monitor8CMonitorEEEb", (void*)&hkRenderMonitor);
    g_hookDragMove        = hookSymbol("_ZN6Layout13Supplementary20CDragStateController9mouseMoveERKN9Hyprutils4Math8Vector2DE", (void*)&hkDragMove);
}

void exitRenderHooks() {
    for (auto* hook : {&g_hookWindowAt, &g_hookWindowSurfaceAt, &g_hookSurfaceBox, &g_hookSurfaceOpaque,
                       &g_hookDrawSurface, &g_hookVisible, &g_hookDamageWindow, &g_hookDamageSurface,
                       &g_hookRenderMonitor, &g_hookDragMove}) {
        if (*hook) {
            (*hook)->unhook();
            *hook = nullptr;
        }
    }
    g_renderStageListener.reset();
    g_zooms.clear();
}

} // namespace CanvasPlugin
