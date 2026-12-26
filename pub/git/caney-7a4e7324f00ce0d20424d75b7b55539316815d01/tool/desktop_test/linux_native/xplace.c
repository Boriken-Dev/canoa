// Moves, sizes, maximises and closes a window by its title on an X server, as a person does through a window manager, or as one would
// where there is none.
//   xplace TITLE get | move X Y | size W H | maximise | close
// `get` prints "x y width height" of the window on the screen, without what a window manager draws around it.
#include <X11/Xatom.h>
#include <X11/Xlib.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static Window find(Display *display, Window under, const char *title) {
  Window root, parent, *children;
  unsigned int count;
  Window found = 0;
  if (!XQueryTree(display, under, &root, &parent, &children, &count)) return 0;
  for (unsigned int i = 0; i < count && !found; i++) {
    char *name = NULL;
    XWindowAttributes at;
    if (XFetchName(display, children[i], &name) && name && !strcmp(name, title) &&
        XGetWindowAttributes(display, children[i], &at) && at.map_state == IsViewable)
      found = children[i];
    if (name) XFree(name);
    if (!found) found = find(display, children[i], title);
  }
  if (children) XFree(children);
  return found;
}

int main(int argc, char **argv) {
  Display *display = XOpenDisplay(NULL);
  if (!display || argc < 3) return 2;
  Window window = find(display, DefaultRootWindow(display), argv[1]);
  if (!window) return 1;
  if (!strcmp(argv[2], "get")) {
    XWindowAttributes at;
    Window child;
    int x, y;
    XGetWindowAttributes(display, window, &at);
    XTranslateCoordinates(display, window, DefaultRootWindow(display), 0, 0, &x, &y, &child);
    printf("%d %d %d %d\n", x, y, at.width, at.height);
  } else if (!strcmp(argv[2], "move") && argc == 5) {
    XMoveWindow(display, window, atoi(argv[3]), atoi(argv[4]));
  } else if (!strcmp(argv[2], "size") && argc == 5) {
    XResizeWindow(display, window, atoi(argv[3]), atoi(argv[4]));
  } else if (!strcmp(argv[2], "maximise")) {
    XEvent event = {0};
    event.xclient.type = ClientMessage;
    event.xclient.window = window;
    event.xclient.message_type = XInternAtom(display, "_NET_WM_STATE", False);
    event.xclient.format = 32;
    // _NET_WM_STATE_ADD, by a pager (a person's own choice).
    event.xclient.data.l[0] = 1;
    event.xclient.data.l[1] = XInternAtom(display, "_NET_WM_STATE_MAXIMIZED_HORZ", False);
    event.xclient.data.l[2] = XInternAtom(display, "_NET_WM_STATE_MAXIMIZED_VERT", False);
    event.xclient.data.l[3] = 2;
    XSendEvent(display, DefaultRootWindow(display), False, SubstructureNotifyMask | SubstructureRedirectMask, &event);
  } else if (!strcmp(argv[2], "close")) {
    XEvent event = {0};
    event.xclient.type = ClientMessage;
    event.xclient.window = window;
    event.xclient.message_type = XInternAtom(display, "WM_PROTOCOLS", False);
    event.xclient.format = 32;
    event.xclient.data.l[0] = XInternAtom(display, "WM_DELETE_WINDOW", False);
    event.xclient.data.l[1] = CurrentTime;
    XSendEvent(display, window, False, NoEventMask, &event);
  } else {
    return 2;
  }
  XSync(display, False);
  return 0;
}
