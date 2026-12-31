# Forms gallery

The standalone Forms entry shows `CaneyForm` and `showCaneyFormDialog`.
Use the appearance button to change the look, language and brightness.
Enter `reserved` as the connection name to see a save refusal at its field.
Change the credential choice to see the password or file reference.
The two "Sources on pages" buttons show a list of a dozen entries on pages of
its own (`widget: pages`), in a dialog and as a page. Give a source the
address `reserved` to see a refusal open the pages on the way to it. Its
"Access rules" are a list of two short fields, an entry a line, and "Allowed
hosts" a list of texts written in one box.

With arrow steering, open a source's empty Recorders list. Its Add button
gets the focus, ready for OK.

Set the server name to `offline`, open Recorders and save. The refusal appears
above the open page, in the dialog too.

From this folder, add a desktop runner with
`flutter create --empty --platforms=windows,macos,linux .`, then run with
`flutter run -d windows` (or `macos` or `linux`). This gallery needs Rust
for guatiao's native library. The main gallery can run without it.
