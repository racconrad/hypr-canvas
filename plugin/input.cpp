#include "state.hpp"

#include <hyprland/src/devices/IPointer.hpp>
#include <hyprland/src/event/EventBus.hpp>
#include <hyprland/src/input/Keys.hpp>
#include <hyprland/src/managers/input/InputManager.hpp>

#include <cmath>
#include <cstdlib>
#include <linux/input-event-codes.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <unistd.h>

namespace CanvasPlugin {

static CHyprSignalListener g_mouseButtonListener;
static CHyprSignalListener g_mouseAxisListener;
static CHyprSignalListener g_pinchBeginListener;
static CHyprSignalListener g_pinchUpdateListener;
static CHyprSignalListener g_pinchEndListener;
static CHyprSignalListener g_swipeBeginListener;
static CHyprSignalListener g_swipeUpdateListener;
static CHyprSignalListener g_swipeEndListener;

static bool   g_dragActive     = false;
static bool   g_pinchActive    = false;
static bool   g_swipeActive    = false;
static double g_lastPinchScale = 1.0;
static double g_axisAccX       = 0.0;
static double g_axisAccY       = 0.0;
static double g_zoomAxisAcc    = 0.0;

// Configurable touchpad parameters (updated via hl.plugin.canvas.config).
static double g_tpSpeed        = 2.2;
static double g_tpZoomSpeed    = 0.008;
static bool   g_tpInvert       = false;
static bool   g_tpPinch        = true;
static int    g_tpSwipeFingers = 4;

static void sendDaemon(const std::string& msg) {
    const char* rt   = std::getenv("XDG_RUNTIME_DIR");
    std::string path = std::string(rt ? rt : "/tmp") + "/hypr-canvas.sock";
    int         fd   = socket(AF_UNIX, SOCK_STREAM | SOCK_NONBLOCK | SOCK_CLOEXEC, 0);
    if (fd < 0)
        return;
    sockaddr_un addr{};
    addr.sun_family = AF_UNIX;
    if (path.size() < sizeof(addr.sun_path)) {
        std::copy(path.begin(), path.end(), addr.sun_path);
        if (connect(fd, reinterpret_cast<sockaddr*>(&addr), sizeof(addr)) == 0)
            (void)write(fd, msg.data(), msg.size());
    }
    close(fd);
}

static Input::ModifierMask currentMods() {
    return g_pInputManager ? g_pInputManager->getModsFromAllKBs() : Input::HL_MODIFIER_NONE;
}

void setDragWatch(bool active) {
    g_dragActive = active;
}

void setTouchpadConfig(double speed, double zoomSpeed, bool invert, bool pinch, int swipeFingers) {
    g_tpSpeed        = std::clamp(speed, 0.2, 8.0);
    g_tpZoomSpeed    = std::clamp(zoomSpeed, 0.001, 0.05);
    g_tpInvert       = invert;
    g_tpPinch        = pinch;
    g_tpSwipeFingers = (swipeFingers == 0 || swipeFingers == 3 || swipeFingers == 4) ? swipeFingers : 4;
}

void initInputListeners() {
    // End any active drag on physical button release regardless of modifier release order.
    g_mouseButtonListener = Event::bus()->m_events.input.mouse.button.listen([](IPointer::SButtonEvent e, Event::SCallbackInfo&) {
        if (g_dragActive && e.state == WL_POINTER_BUTTON_STATE_RELEASED && (e.button == BTN_LEFT || e.button == BTN_MIDDLE)) {
            g_dragActive = false;
            sendDaemon("drag-end");
        }
    });

    // Continuous touchpad 2-finger pan (Super+Alt+scroll) and zoom (Super+Ctrl+scroll).
    g_mouseAxisListener = Event::bus()->m_events.input.mouse.axis.listen([](IPointer::SAxisEvent e, Event::SCallbackInfo& info) {
        if (e.source != WL_POINTER_AXIS_SOURCE_FINGER && e.source != WL_POINTER_AXIS_SOURCE_CONTINUOUS)
            return;
        const auto mods = currentMods();
        if (!(mods & Input::HL_MODIFIER_META))
            return;
        if (mods & Input::HL_MODIFIER_ALT) {
            info.cancelled = true;
            const double dir = g_tpInvert ? -1.0 : 1.0;
            if (e.axis == WL_POINTER_AXIS_HORIZONTAL_SCROLL)
                g_axisAccX += e.delta * g_tpSpeed * dir;
            else
                g_axisAccY += e.delta * g_tpSpeed * dir;
            const int ix = static_cast<int>(std::lround(g_axisAccX));
            const int iy = static_cast<int>(std::lround(g_axisAccY));
            if (std::abs(ix) >= 3 || std::abs(iy) >= 3) {
                g_axisAccX -= ix;
                g_axisAccY -= iy;
                sendDaemon("pan-smooth " + std::to_string(ix) + " " + std::to_string(iy));
            }
        } else if ((mods & Input::HL_MODIFIER_CTRL) && e.axis == WL_POINTER_AXIS_VERTICAL_SCROLL) {
            info.cancelled = true;
            g_zoomAxisAcc += e.delta;
            if (std::abs(g_zoomAxisAcc) >= 8.0) {
                const double ratio = std::exp(-g_zoomAxisAcc * g_tpZoomSpeed);
                g_zoomAxisAcc      = 0.0;
                sendDaemon("zoom-by " + std::to_string(ratio));
            }
        }
    });

    // Continuous 2/3-finger touchpad pinch zoom while holding Super.
    g_pinchBeginListener = Event::bus()->m_events.gesture.pinch.begin.listen([](IPointer::SPinchBeginEvent, Event::SCallbackInfo& info) {
        if (g_tpPinch && (currentMods() & Input::HL_MODIFIER_META)) {
            g_pinchActive    = true;
            g_lastPinchScale = 1.0;
            info.cancelled   = true;
        }
    });
    g_pinchUpdateListener = Event::bus()->m_events.gesture.pinch.update.listen([](IPointer::SPinchUpdateEvent e, Event::SCallbackInfo& info) {
        if (!g_pinchActive)
            return;
        info.cancelled = true;
        if (e.scale > 0.05 && g_lastPinchScale > 0.05) {
            const double ratio = e.scale / g_lastPinchScale;
            if (std::abs(ratio - 1.0) >= 0.02) {
                g_lastPinchScale = e.scale;
                sendDaemon("zoom-by " + std::to_string(ratio));
            }
        }
    });
    g_pinchEndListener = Event::bus()->m_events.gesture.pinch.end.listen([](IPointer::SPinchEndEvent, Event::SCallbackInfo& info) {
        if (g_pinchActive) {
            g_pinchActive  = false;
            info.cancelled = true;
        }
    });

    // Continuous multi-finger swipe (configurable finger count) or Super+3-finger swipe to pan in both axes.
    g_swipeBeginListener = Event::bus()->m_events.gesture.swipe.begin.listen([](IPointer::SSwipeBeginEvent e, Event::SCallbackInfo& info) {
        if (g_tpSwipeFingers == 0)
            return;
        const auto mods = currentMods();
        const bool plain = static_cast<int>(e.fingers) == g_tpSwipeFingers;
        const bool modded = e.fingers == 3 && (mods & Input::HL_MODIFIER_META);
        if (plain || modded) {
            g_swipeActive  = true;
            info.cancelled = true;
        }
    });
    g_swipeUpdateListener = Event::bus()->m_events.gesture.swipe.update.listen([](IPointer::SSwipeUpdateEvent e, Event::SCallbackInfo& info) {
        if (!g_swipeActive)
            return;
        info.cancelled   = true;
        const double dir = g_tpInvert ? 1.0 : -1.0;
        const int dx     = static_cast<int>(std::lround(e.delta.x * g_tpSpeed * dir));
        const int dy     = static_cast<int>(std::lround(e.delta.y * g_tpSpeed * dir));
        if (dx != 0 || dy != 0)
            sendDaemon("pan-smooth " + std::to_string(dx) + " " + std::to_string(dy));
    });
    g_swipeEndListener = Event::bus()->m_events.gesture.swipe.end.listen([](IPointer::SSwipeEndEvent, Event::SCallbackInfo& info) {
        if (g_swipeActive) {
            g_swipeActive  = false;
            info.cancelled = true;
        }
    });
}

void exitInputListeners() {
    g_mouseButtonListener.reset();
    g_mouseAxisListener.reset();
    g_pinchBeginListener.reset();
    g_pinchUpdateListener.reset();
    g_pinchEndListener.reset();
    g_swipeBeginListener.reset();
    g_swipeUpdateListener.reset();
    g_swipeEndListener.reset();
    g_dragActive  = false;
    g_pinchActive = false;
    g_swipeActive = false;
}

} // namespace CanvasPlugin
