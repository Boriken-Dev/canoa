// A GTK 3 window that offers files as another program does, told what to offer by commands on its input, one a line:
//
//   drag [--actions copy|move|copy,move] TARGET=FILE...   a drag that begins when the pointer is pressed in the window and moved
//   clipboard TARGET=FILE...                              the clipboard: on X11 at once, on Wayland at the next press in the
//                                                         window (Wayland gives the clipboard only after an input event)
//   paste TARGET                                          asks the clipboard for TARGET as a program that pastes does: "pasted
//                                                         TARGET BYTES MS SHA1", or "pasted TARGET none MS"; TARGETS gives
//                                                         "targets NAME,NAME..."
//   several TARGET TARGET                                 X11 alone: both targets in one request (MULTIPLE), over a connection of its
//                                                         own: "several BYTES BYTES MS", with -1 for one refused, or "several none MS"
//   token                                                 an activation token from the compositor for its last press, as a
//                                                         notification server gets one: "token TOKEN", or "token none"
//
// Each TARGET is offered with the bytes of its FILE, read when the command comes. One process serves a whole run: in a headless
// sway an X11 window mapped after another X11 client ended may get no press at all.
//
//   cc -o caney-source source.c $(pkg-config --cflags --libs gtk+-3.0) -lX11
//   caney-source TITLE
//
// It prints, one a line: "shown" once its window is drawn, "offered" after each command, "pressed" for each press of a button in
// it, and "get TARGET", "end", "failed N"
// (drag) or "changed", "owned", "get TARGET", "cleared" (clipboard) as GTK tells them.
#include <gtk/gtk.h>
#ifdef GDK_WINDOWING_X11
#include <gdk/gdkx.h>
#endif
#include <stdio.h>
#include <string.h>

static int count;
static GtkTargetEntry *entries;
static GBytes **contents;
static gboolean clipboard_mode;
static GtkWidget *box;

static void say(const char *what, const char *detail) {
  printf(detail == NULL ? "%s\n" : "%s %s\n", what, detail);
  fflush(stdout);
}

static void give(GtkSelectionData *selection, guint info) {
  if (info >= (guint)count) return;
  gsize length = 0;
  const guchar *data = g_bytes_get_data(contents[info], &length);
  say("get", entries[info].target);
  gtk_selection_data_set(selection, gtk_selection_data_get_target(selection), 8, data, (gint)length);
}

static void drag_get(GtkWidget *widget, GdkDragContext *context, GtkSelectionData *selection, guint info, guint time,
                     gpointer data) {
  give(selection, info);
}

static void drag_end(GtkWidget *widget, GdkDragContext *context, gpointer data) { say("end", NULL); }

static gboolean drag_failed(GtkWidget *widget, GdkDragContext *context, GtkDragResult result, gpointer data) {
  char number[16];
  snprintf(number, sizeof number, "%d", (int)result);
  say("failed", number);
  return FALSE;
}

static void clipboard_get(GtkClipboard *clipboard, GtkSelectionData *selection, guint info, gpointer data) {
  give(selection, info);
}

static void clipboard_clear(GtkClipboard *clipboard, gpointer data) { say("cleared", NULL); }

static void changed(GtkClipboard *clipboard, GdkEventOwnerChange *event, gpointer data) { say("changed", NULL); }

static void own(void) {
  GtkClipboard *clipboard = gtk_clipboard_get(GDK_SELECTION_CLIPBOARD);
  if (gtk_clipboard_set_with_data(clipboard, entries, count, clipboard_get, clipboard_clear, NULL)) {
    say("owned", NULL);
  } else {
    say("not owned", NULL);
  }
}

typedef struct {
  char *target;
  gint64 since;
} Paste;

#ifdef GDK_WINDOWING_X11
// On X11 what is large comes in pieces: the owner writes each as a property of this program's window, once this program has deleted the
// one before. The server stamps both, so its times say on whom each piece waited.
static struct {
  int count;
  gint64 begun, last, owner, own, longest_owner, longest_own;
} pieces;

static GdkFilterReturn piece(GdkXEvent *native, GdkEvent *event, gpointer data) {
  XPropertyEvent *it = native;
  if (it->type != PropertyNotify || it->atom != gdk_x11_get_xatom_by_name("GDK_SELECTION")) return GDK_FILTER_CONTINUE;
  gint64 waited = pieces.last == 0 ? 0 : (gint64)it->time - pieces.last;
  if (it->state == PropertyNewValue) {
    pieces.count++;
    pieces.owner += waited;
    pieces.longest_owner = MAX(pieces.longest_owner, waited);
  } else {
    pieces.own += waited;
    pieces.longest_own = MAX(pieces.longest_own, waited);
  }
  if (pieces.begun == 0) pieces.begun = it->time;
  pieces.last = it->time;
  return GDK_FILTER_CONTINUE;
}
#endif

static void received(GtkClipboard *clipboard, GtkSelectionData *selection, gpointer data) {
#ifdef GDK_WINDOWING_X11
  if (pieces.count > 2) {
    printf("pieces %d in %ld ms, waited for the owner %ld (at most %ld), for this program %ld (at most %ld)\n", pieces.count,
           (long)(pieces.last - pieces.begun), (long)pieces.owner, (long)pieces.longest_owner, (long)pieces.own, (long)pieces.longest_own);
  }
#endif
  Paste *paste = data;
  gint length = gtk_selection_data_get_length(selection);
  long took = (long)((g_get_monotonic_time() - paste->since) / 1000);
  GdkAtom *atoms = NULL;
  gint found = 0;
  if (strcmp(paste->target, "TARGETS") == 0 && gtk_selection_data_get_targets(selection, &atoms, &found)) {
    GString *names = g_string_new(NULL);
    for (int at = 0; at < found; at++) {
      gchar *name = gdk_atom_name(atoms[at]);
      g_string_append_printf(names, at == 0 ? "%s" : ",%s", name);
      g_free(name);
    }
    say("targets", names->str);
    g_string_free(names, TRUE);
    g_free(atoms);
  } else if (length < 0) {
    printf("pasted %s none %ld\n", paste->target, took);
  } else {
    gchar *sum = g_compute_checksum_for_data(G_CHECKSUM_SHA1, gtk_selection_data_get_data(selection), length);
    printf("pasted %s %d %ld %s\n", paste->target, length, took, sum);
    g_free(sum);
  }
  fflush(stdout);
  g_free(paste->target);
  g_free(paste);
}

static void ask(const char *target) {
  Paste *paste = g_new0(Paste, 1);
  paste->target = g_strdup(target);
  paste->since = g_get_monotonic_time();
#ifdef GDK_WINDOWING_X11
  memset(&pieces, 0, sizeof pieces);
#endif
  gtk_clipboard_request_contents(gtk_clipboard_get(GDK_SELECTION_CLIPBOARD), gdk_atom_intern(target, FALSE), received,
                                 paste);
}

#ifdef GDK_WINDOWING_X11
static void several(const char *first, const char *second) {
  gint64 since = g_get_monotonic_time();
  Display *display = XOpenDisplay(NULL);
  Window window = XCreateSimpleWindow(display, DefaultRootWindow(display), 0, 0, 1, 1, 0, 0, 0);
  Atom slot = XInternAtom(display, "CANEY_SEVERAL", False), pair = XInternAtom(display, "ATOM_PAIR", False);
  Atom pairs[4] = {XInternAtom(display, first, False), XInternAtom(display, "CANEY_FIRST", False),
                   XInternAtom(display, second, False), XInternAtom(display, "CANEY_SECOND", False)};
  XChangeProperty(display, window, slot, pair, 32, PropModeReplace, (unsigned char *)pairs, 4);
  XConvertSelection(display, XInternAtom(display, "CLIPBOARD", False), XInternAtom(display, "MULTIPLE", False), slot, window,
                    CurrentTime);
  XFlush(display);
  XEvent event;
  gboolean came = FALSE;
  while (!came && g_get_monotonic_time() - since < 15 * G_USEC_PER_SEC) {
    came = XCheckTypedWindowEvent(display, window, SelectionNotify, &event);
    if (!came) g_usleep(10000);
  }
  long took = (long)((g_get_monotonic_time() - since) / 1000);
  if (!came || event.xselection.property == None) {
    printf("several none %ld\n", took);
  } else {
    long bytes[2];
    for (int at = 0; at < 2; at++) {
      Atom type = None;
      int format = 0;
      unsigned long items = 0, left = 0;
      unsigned char *data = NULL;
      XGetWindowProperty(display, window, pairs[at * 2 + 1], 0, 1 << 20, False, AnyPropertyType, &type, &format, &items, &left, &data);
      bytes[at] = type == None ? -1 : (long)items;
      if (data != NULL) XFree(data);
    }
    printf("several %ld %ld %ld\n", bytes[0], bytes[1], took);
  }
  fflush(stdout);
  XCloseDisplay(display);
}
#endif

static gboolean pressed(GtkWidget *widget, GdkEventButton *event, gpointer data) {
  say("pressed", NULL);
  if (!clipboard_mode) return FALSE;
  own();
  return TRUE;
}

static gboolean drawn(GtkWidget *widget, cairo_t *cairo, gpointer data) {
  static gboolean told;
  cairo_set_source_rgb(cairo, 0.9, 0.6, 0.2);
  cairo_paint(cairo);
  if (!told) {
    told = TRUE;
    say("shown", NULL);
  }
  return FALSE;
}

static void forget(void) {
  for (int at = 0; at < count; at++) {
    g_free(entries[at].target);
    g_bytes_unref(contents[at]);
  }
  g_free(entries);
  g_free(contents);
  entries = NULL;
  contents = NULL;
  count = 0;
}

// Takes one command: what to offer from now on.
static gboolean command(gchar *line) {
  gchar **words = g_strsplit(g_strstrip(line), " ", -1);
  int length = (int)g_strv_length(words);
  if (length < 1) {
    g_strfreev(words);
    return FALSE;
  }
  if (strcmp(words[0], "token") == 0) {
    GdkAppLaunchContext *context = gdk_display_get_app_launch_context(gdk_display_get_default());
    char *token = g_app_launch_context_get_startup_notify_id(G_APP_LAUNCH_CONTEXT(context), NULL, NULL);
    say("token", token != NULL && token[0] != '\0' ? token : "none");
    g_free(token);
    g_object_unref(context);
    g_strfreev(words);
    return TRUE;
  }
  if (strcmp(words[0], "paste") == 0 && length == 2) {
    ask(words[1]);
    g_strfreev(words);
    return TRUE;
  }
#ifdef GDK_WINDOWING_X11
  if (strcmp(words[0], "several") == 0 && length == 3) {
    several(words[1], words[2]);
    g_strfreev(words);
    return TRUE;
  }
#endif
  gboolean drag = strcmp(words[0], "drag") == 0;
  if (!drag && strcmp(words[0], "clipboard") != 0) {
    fprintf(stderr, "unknown command: %s\n", words[0]);
    g_strfreev(words);
    return FALSE;
  }
  forget();
  GdkDragAction actions = GDK_ACTION_COPY;
  entries = g_new0(GtkTargetEntry, length);
  contents = g_new0(GBytes *, length);
  for (int at = 1; at < length; at++) {
    if (strcmp(words[at], "--actions") == 0 && at + 1 < length) {
      const char *given = words[++at];
      actions = (strstr(given, "copy") ? GDK_ACTION_COPY : 0) | (strstr(given, "move") ? GDK_ACTION_MOVE : 0);
      continue;
    }
    // A target's name may hold '=' itself ("text/plain;charset=utf-8"): the file follows the last one.
    char *equals = strrchr(words[at], '=');
    gchar *data = NULL;
    gsize size = 0;
    if (equals == NULL || !g_file_get_contents(equals + 1, &data, &size, NULL)) {
      fprintf(stderr, "not TARGET=FILE: %s\n", words[at]);
      continue;
    }
    entries[count].target = g_strndup(words[at], equals - words[at]);
    entries[count].info = count;
    contents[count] = g_bytes_new_take(data, size);
    count++;
  }
  g_strfreev(words);
  clipboard_mode = !drag;
  gtk_drag_source_unset(box);
  if (drag) gtk_drag_source_set(box, GDK_BUTTON1_MASK, entries, count, actions);
  say("offered", NULL);
#ifdef GDK_WINDOWING_X11
  // An X11 selection may be owned at any time; Wayland's only after an input event, so there it waits for a press.
  if (clipboard_mode && GDK_IS_X11_DISPLAY(gdk_display_get_default())) own();
#endif
  return TRUE;
}

static gboolean input(GIOChannel *channel, GIOCondition condition, gpointer data) {
  gchar *line = NULL;
  GIOStatus status = g_io_channel_read_line(channel, &line, NULL, NULL, NULL);
  if (status == G_IO_STATUS_EOF || status == G_IO_STATUS_ERROR) {
    gtk_main_quit();
    return FALSE;
  }
  if (line != NULL) command(line);
  g_free(line);
  return TRUE;
}

int main(int argc, char **argv) {
  gtk_init(&argc, &argv);
  if (argc < 2) {
    fprintf(stderr, "usage: caney-source TITLE\n");
    return 2;
  }
  GtkWidget *window = gtk_window_new(GTK_WINDOW_TOPLEVEL);
  gtk_window_set_title(GTK_WINDOW(window), argv[1]);
  gtk_window_set_default_size(GTK_WINDOW(window), 240, 200);
  g_signal_connect(window, "destroy", G_CALLBACK(gtk_main_quit), NULL);
  box = gtk_event_box_new();
  gtk_widget_set_app_paintable(box, TRUE);
  g_signal_connect(box, "draw", G_CALLBACK(drawn), NULL);
  g_signal_connect(box, "drag-data-get", G_CALLBACK(drag_get), NULL);
  g_signal_connect(box, "drag-end", G_CALLBACK(drag_end), NULL);
  g_signal_connect(box, "drag-failed", G_CALLBACK(drag_failed), NULL);
  g_signal_connect(box, "button-press-event", G_CALLBACK(pressed), NULL);
  gtk_container_add(GTK_CONTAINER(window), box);
  gtk_widget_show_all(window);
  g_signal_connect(gtk_clipboard_get(GDK_SELECTION_CLIPBOARD), "owner-change", G_CALLBACK(changed), NULL);
  GIOChannel *channel = g_io_channel_unix_new(0);
  g_io_add_watch(channel, G_IO_IN | G_IO_HUP | G_IO_ERR, input, NULL);
#ifdef GDK_WINDOWING_X11
  if (GDK_IS_X11_DISPLAY(gdk_display_get_default())) gdk_window_add_filter(NULL, piece, NULL);
#endif
  gtk_main();
  return 0;
}
