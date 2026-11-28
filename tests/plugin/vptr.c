// Test helper: a virtual pointer driven from stdin. Commands: abs X Y W H | rel DX DY | down | up | sleep MS
#include <stdio.h>
#include <string.h>
#include <time.h>
#include <unistd.h>
#include <wayland-client.h>
#include "vptr-client.h"

static struct wl_seat *seat;
static struct zwlr_virtual_pointer_manager_v1 *mgr;

static void global(void *d, struct wl_registry *r, uint32_t name, const char *iface, uint32_t v) {
    if (!strcmp(iface, "wl_seat") && !seat) seat = wl_registry_bind(r, name, &wl_seat_interface, 1);
    else if (!strcmp(iface, "zwlr_virtual_pointer_manager_v1")) mgr = wl_registry_bind(r, name, &zwlr_virtual_pointer_manager_v1_interface, 1);
}
static void gone(void *d, struct wl_registry *r, uint32_t n) {}
static const struct wl_registry_listener rl = {global, gone};

static uint32_t now(void) {
    struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

int main(void) {
    struct wl_display *dpy = wl_display_connect(NULL);
    if (!dpy) return 1;
    wl_registry_add_listener(wl_display_get_registry(dpy), &rl, NULL);
    wl_display_roundtrip(dpy);
    if (!mgr || !seat) { fprintf(stderr, "no virtual pointer support\n"); return 1; }
    struct zwlr_virtual_pointer_v1 *p = zwlr_virtual_pointer_manager_v1_create_virtual_pointer(mgr, seat);
    char cmd[16]; int a, b, c, d;
    while (scanf("%15s", cmd) == 1) {
        if (!strcmp(cmd, "abs") && scanf("%d %d %d %d", &a, &b, &c, &d) == 4) zwlr_virtual_pointer_v1_motion_absolute(p, now(), a, b, c, d);
        else if (!strcmp(cmd, "rel") && scanf("%d %d", &a, &b) == 2) zwlr_virtual_pointer_v1_motion(p, now(), wl_fixed_from_int(a), wl_fixed_from_int(b));
        else if (!strcmp(cmd, "down")) zwlr_virtual_pointer_v1_button(p, now(), 272, 1);
        else if (!strcmp(cmd, "up")) zwlr_virtual_pointer_v1_button(p, now(), 272, 0);
        else if (!strcmp(cmd, "sleep") && scanf("%d", &a) == 1) usleep(a * 1000);
        zwlr_virtual_pointer_v1_frame(p);
        wl_display_roundtrip(dpy);
    }
    return 0;
}
