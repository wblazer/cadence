#define _GNU_SOURCE
#include <linux/input-event-codes.h>
#include <stdio.h>
#include <string.h>
#include <sys/mman.h>
#include <time.h>
#include <unistd.h>
#include <wayland-client.h>
#include <xkbcommon/xkbcommon.h>
#include "keyboard.h"
#include "pointer.h"

static struct wl_seat *seat;
static struct zwlr_virtual_pointer_manager_v1 *pointers;
static struct zwp_virtual_keyboard_manager_v1 *keyboards;

static void global(void *data, struct wl_registry *reg, uint32_t name, const char *kind, uint32_t version) {
    (void)data; (void)version;
    if (!strcmp(kind, wl_seat_interface.name)) seat = wl_registry_bind(reg, name, &wl_seat_interface, 1);
    if (!strcmp(kind, zwlr_virtual_pointer_manager_v1_interface.name)) pointers = wl_registry_bind(reg, name, &zwlr_virtual_pointer_manager_v1_interface, 1);
    if (!strcmp(kind, zwp_virtual_keyboard_manager_v1_interface.name)) keyboards = wl_registry_bind(reg, name, &zwp_virtual_keyboard_manager_v1_interface, 1);
}
static void gone(void *data, struct wl_registry *reg, uint32_t name) { (void)data; (void)reg; (void)name; }

static uint32_t now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (uint32_t)(t.tv_sec * 1000 + t.tv_nsec / 1000000);
}

int main(void) {
    struct wl_display *display = wl_display_connect(NULL);
    if (!display) return 1;
    wl_registry_add_listener(wl_display_get_registry(display), &(struct wl_registry_listener){ global, gone }, NULL);
    wl_display_roundtrip(display);
    if (!seat || !pointers || !keyboards) return 2;
    struct zwlr_virtual_pointer_v1 *pointer = zwlr_virtual_pointer_manager_v1_create_virtual_pointer(pointers, seat);
    struct zwp_virtual_keyboard_v1 *keyboard = zwp_virtual_keyboard_manager_v1_create_virtual_keyboard(keyboards, seat);
    struct xkb_keymap *map = xkb_keymap_new_from_names(xkb_context_new(0), &(struct xkb_rule_names){ .layout = "us" }, 0);
    char *text = xkb_keymap_get_as_string(map, XKB_KEYMAP_FORMAT_TEXT_V1);
    size_t size = strlen(text) + 1;
    int fd = memfd_create("keymap", 0);
    if (write(fd, text, size) != (ssize_t)size) return 3;
    zwp_virtual_keyboard_v1_keymap(keyboard, WL_KEYBOARD_KEYMAP_FORMAT_XKB_V1, fd, size);
    wl_display_roundtrip(display);
    puts("ready");
    fflush(stdout);
    char op[16];
    double a, b;
    uint32_t mods = 0;
    while (scanf("%15s %lf %lf", op, &a, &b) == 3) {
        if (!strcmp(op, "move")) zwlr_virtual_pointer_v1_motion_absolute(pointer, now(), a, b, 1280, 800);
        if (!strcmp(op, "button")) zwlr_virtual_pointer_v1_button(pointer, now(), a, b);
        if (!strcmp(op, "scroll")) {
            zwlr_virtual_pointer_v1_axis_source(pointer, WL_POINTER_AXIS_SOURCE_WHEEL);
            zwlr_virtual_pointer_v1_axis(pointer, now(), a, wl_fixed_from_double(b));
        }
        if (!strcmp(op, "notch")) {
            zwlr_virtual_pointer_v1_axis_source(pointer, WL_POINTER_AXIS_SOURCE_WHEEL);
            zwlr_virtual_pointer_v1_axis_discrete(pointer, now(), 0, wl_fixed_from_double(b), a);
        }
        if (!strcmp(op, "finger")) {
            zwlr_virtual_pointer_v1_axis_source(pointer, WL_POINTER_AXIS_SOURCE_FINGER);
            zwlr_virtual_pointer_v1_axis(pointer, now(), a, wl_fixed_from_double(b));
        }
        zwlr_virtual_pointer_v1_frame(pointer);
        if (!strcmp(op, "key")) {
            zwp_virtual_keyboard_v1_key(keyboard, now(), a, b);
            uint32_t bit = a == KEY_LEFTSHIFT ? 1 : a == KEY_LEFTCTRL ? 4 : a == KEY_LEFTALT ? 8 : 0;
            if (bit) {
                mods = b ? mods | bit : mods & ~bit;
                zwp_virtual_keyboard_v1_modifiers(keyboard, mods, 0, 0, 0);
            }
        }
        wl_display_roundtrip(display);
        puts("ok");
        fflush(stdout);
    }
    return 0;
}
