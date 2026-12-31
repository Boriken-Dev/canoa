// A virtual pointer and keyboard in a wlroots compositor, driven by commands on its input, one a line:
//
//   move X Y WIDTH HEIGHT   the pointer to the point X, Y of an extent of WIDTH by HEIGHT, which the compositor spreads over its layout
//   by DX DY                the pointer moved by that much, as a mouse says it
//   press | release         the left button
//   keys CODE...            each evdev key code pressed in order, then released in reverse order ("keys 29 47" is Ctrl+V)
//   hold CODE... | drop CODE...   the first half of `keys`, and the second
//   locks MASK              what is locked from the next key on: 2 is Caps Lock, 16 Num Lock
//   down CODE | up CODE     one key that is no modifier, to hold it while something else happens
//
// Its events go through the seat as a mouse's and a keyboard's do: a drag begun with the pointer moves (sway's `seat - cursor`
// sends no motion while a button is down), and the keyboard has the usual US keymap, which Xwayland reads as well (wtype gives
// a keymap of its own that Xwayland does not take). Prints "ready", then "ok" after each command once the compositor has it.
//
//   wayland-scanner client-header virtual-pointer.xml vp.h && wayland-scanner private-code virtual-pointer.xml vp.c
//   wayland-scanner client-header virtual-keyboard.xml vk.h && wayland-scanner private-code virtual-keyboard.xml vk.c
//   cc -o caney-input input.c vp.c vk.c -lwayland-client -lxkbcommon
#define _GNU_SOURCE
#include <linux/input-event-codes.h>
#include <poll.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <time.h>
#include <unistd.h>
#include <wayland-client.h>
#include <xkbcommon/xkbcommon.h>

#include "vk.h"
#include "vp.h"

static struct zwlr_virtual_pointer_manager_v1 *pointers;
static struct zwp_virtual_keyboard_manager_v1 *keyboards;
static struct wl_seat *seat;

static void global(void *data, struct wl_registry *registry, uint32_t name, const char *interface, uint32_t version) {
  if (strcmp(interface, zwlr_virtual_pointer_manager_v1_interface.name) == 0) {
    pointers = wl_registry_bind(registry, name, &zwlr_virtual_pointer_manager_v1_interface, 1);
  } else if (strcmp(interface, zwp_virtual_keyboard_manager_v1_interface.name) == 0) {
    keyboards = wl_registry_bind(registry, name, &zwp_virtual_keyboard_manager_v1_interface, 1);
  } else if (strcmp(interface, wl_seat_interface.name) == 0 && seat == NULL) {
    seat = wl_registry_bind(registry, name, &wl_seat_interface, 1);
  }
}

static void global_remove(void *data, struct wl_registry *registry, uint32_t name) {}

static const struct wl_registry_listener listener = {global, global_remove};

static uint32_t now(void) {
  struct timespec time;
  clock_gettime(CLOCK_MONOTONIC, &time);
  return (uint32_t)(time.tv_sec * 1000 + time.tv_nsec / 1000000);
}

// Gives the keyboard the US keymap, in a memory file the compositor maps.
static int give_keymap(struct zwp_virtual_keyboard_v1 *keyboard) {
  struct xkb_context *context = xkb_context_new(XKB_CONTEXT_NO_FLAGS);
  struct xkb_rule_names names = {.rules = "evdev", .model = "pc105", .layout = "us"};
  struct xkb_keymap *keymap = context ? xkb_keymap_new_from_names(context, &names, XKB_KEYMAP_COMPILE_NO_FLAGS) : NULL;
  char *text = keymap ? xkb_keymap_get_as_string(keymap, XKB_KEYMAP_FORMAT_TEXT_V1) : NULL;
  int result = -1;
  if (text != NULL) {
    size_t size = strlen(text) + 1;
    int fd = memfd_create("caney-keymap", MFD_CLOEXEC);
    if (fd >= 0 && write(fd, text, size) == (ssize_t)size) {
      zwp_virtual_keyboard_v1_keymap(keyboard, WL_KEYBOARD_KEYMAP_FORMAT_XKB_V1, fd, (uint32_t)size);
      result = 0;
    }
    if (fd >= 0) close(fd);
    free(text);
  }
  if (keymap) xkb_keymap_unref(keymap);
  if (context) xkb_context_unref(context);
  return result;
}

int main(void) {
  struct wl_display *display = wl_display_connect(NULL);
  if (display == NULL) {
    fprintf(stderr, "no Wayland display\n");
    return 2;
  }
  struct wl_registry *registry = wl_display_get_registry(display);
  wl_registry_add_listener(registry, &listener, NULL);
  wl_display_roundtrip(display);
  if (pointers == NULL || keyboards == NULL || seat == NULL) {
    fprintf(stderr, "the compositor has no virtual pointer or keyboard\n");
    return 2;
  }
  struct zwlr_virtual_pointer_v1 *pointer = zwlr_virtual_pointer_manager_v1_create_virtual_pointer(pointers, seat);
  struct zwp_virtual_keyboard_v1 *keyboard = zwp_virtual_keyboard_manager_v1_create_virtual_keyboard(keyboards, seat);
  if (give_keymap(keyboard) != 0) {
    fprintf(stderr, "no keymap\n");
    return 2;
  }
  wl_display_roundtrip(display);
  printf("ready\n");
  fflush(stdout);

  char line[256];
  uint32_t locks = 0;
  struct pollfd fds[2] = {{.fd = 0, .events = POLLIN}, {.fd = wl_display_get_fd(display), .events = POLLIN}};
  for (;;) {
    wl_display_flush(display);
    if (poll(fds, 2, -1) < 0) break;
    if (fds[1].revents & POLLIN) {
      if (wl_display_dispatch(display) == -1) break;
    }
    if (!(fds[0].revents & (POLLIN | POLLHUP))) continue;
    if (fgets(line, sizeof line, stdin) == NULL) break;
    unsigned x, y, width, height;
    int dx, dy;
    if (sscanf(line, "move %u %u %u %u", &x, &y, &width, &height) == 4) {
      zwlr_virtual_pointer_v1_motion_absolute(pointer, now(), x, y, width, height);
      zwlr_virtual_pointer_v1_frame(pointer);
    } else if (sscanf(line, "by %d %d", &dx, &dy) == 2) {
      zwlr_virtual_pointer_v1_motion(pointer, now(), wl_fixed_from_int(dx), wl_fixed_from_int(dy));
      zwlr_virtual_pointer_v1_frame(pointer);
    } else if (strncmp(line, "press", 5) == 0) {
      zwlr_virtual_pointer_v1_button(pointer, now(), BTN_LEFT, WL_POINTER_BUTTON_STATE_PRESSED);
      zwlr_virtual_pointer_v1_frame(pointer);
    } else if (strncmp(line, "release", 7) == 0) {
      zwlr_virtual_pointer_v1_button(pointer, now(), BTN_LEFT, WL_POINTER_BUTTON_STATE_RELEASED);
      zwlr_virtual_pointer_v1_frame(pointer);
    } else if (sscanf(line, "down %d", &dx) == 1) {
      zwp_virtual_keyboard_v1_key(keyboard, now(), dx, WL_KEYBOARD_KEY_STATE_PRESSED);
    } else if (sscanf(line, "up %d", &dx) == 1) {
      zwp_virtual_keyboard_v1_key(keyboard, now(), dx, WL_KEYBOARD_KEY_STATE_RELEASED);
    } else if (sscanf(line, "locks %u", &x) == 1) {
      locks = x;
      zwp_virtual_keyboard_v1_modifiers(keyboard, 0, 0, locks, 0);
    } else if (strncmp(line, "keys", 4) == 0 || strncmp(line, "hold", 4) == 0 || strncmp(line, "drop", 4) == 0) {
      unsigned codes[8];
      int count = 0, used = 0;
      const char *rest = line + 4;
      while (count < 8 && sscanf(rest, "%u%n", &codes[count], &used) == 1) {
        rest += used;
        count++;
      }
      // wlroots takes a virtual keyboard's modifiers from it, not from its keys: Shift, Control, Alt (Mod1) and Super (Mod4).
      uint32_t mods = 0;
      for (int at = 0; at < count && line[0] != 'd'; at++) {
        unsigned code = codes[at];
        uint32_t mod = code == KEY_LEFTSHIFT || code == KEY_RIGHTSHIFT ? 1
                       : code == KEY_LEFTCTRL || code == KEY_RIGHTCTRL ? 4
                       : code == KEY_LEFTALT || code == KEY_RIGHTALT   ? 8
                       : code == KEY_LEFTMETA                          ? 64
                                                                       : 0;
        zwp_virtual_keyboard_v1_key(keyboard, now(), code, WL_KEYBOARD_KEY_STATE_PRESSED);
        if (mod != 0) {
          mods |= mod;
          zwp_virtual_keyboard_v1_modifiers(keyboard, mods, 0, locks, 0);
        }
        wl_display_roundtrip(display);
      }
      if (line[0] == 'h') count = 0;
      for (int at = count - 1; at >= 0; at--) {
        zwp_virtual_keyboard_v1_key(keyboard, now(), codes[at], WL_KEYBOARD_KEY_STATE_RELEASED);
        wl_display_roundtrip(display);
      }
      if (line[0] != 'h') zwp_virtual_keyboard_v1_modifiers(keyboard, 0, 0, locks, 0);
    } else {
      fprintf(stderr, "unknown command: %s", line);
      continue;
    }
    wl_display_roundtrip(display);
    printf("ok\n");
    fflush(stdout);
  }
  zwlr_virtual_pointer_v1_destroy(pointer);
  zwp_virtual_keyboard_v1_destroy(keyboard);
  wl_display_roundtrip(display);
  wl_display_disconnect(display);
  return 0;
}
