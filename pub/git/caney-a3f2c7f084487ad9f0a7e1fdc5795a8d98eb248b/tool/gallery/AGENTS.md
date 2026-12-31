# The gallery

An app that shows every widget `package:caney/caney.dart`, `terminal.dart`, `markdown.dart`, `code.dart`, `diff.dart`,
`viewers.dart` and `package:caney_player/elsewhere_widgets.dart` export, in a `ShellFrame` of its own, each with the code that makes it. In its top bar: the
width, the look (its own colours, or one of the basic ones), the room for a finger, right to left, dark (the mode: every look in both sides), and a palette over all entries. The entry shown is in the address.

- Run it: `flutter run -d chrome` here, or any desktop after `flutter create . --platforms windows` (its runners are not kept).
- An entry is a `GalleryEntry` in `lib/entries/<group>.dart`: an id, a title, the widgets it is an example of and a builder. Its code is what stands between
  `//> <id>` and `//<` in that file, so the code shown is the code that runs. Keep it short enough to copy.
- `test/gallery_test.dart` at the root fails when a widget caney exports is in no entry, and draws each entry in light and dark, for a pointer and a finger, narrow
  and right to left. A widget that has nothing to draw alone (a scope) belongs to the entry that uses it.
- **Pictures**, from the root: `flutter test tool/gallery/pictures.dart` writes the README's to `docs/gallery/`, in the Roboto and the icons of the Flutter that runs it.
  With `CANEY_GALLERY_ALL=<folder>` it writes every entry in six looks (two with text at 200%) there instead: look at those after a change to a widget. No window is opened.
- In a browser the code is in the browser's own font, since the page has no `monospace` one.

The Forms entry in `forms/` shows `CaneyForm`, its shell dialog and a list on
pages of its own in a standalone gallery app. Its README gives the command to
run it with guatiao.
