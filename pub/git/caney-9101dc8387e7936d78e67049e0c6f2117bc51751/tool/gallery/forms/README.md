# Forms gallery

The standalone Forms entry shows `CaneyForm` and `showCaneyFormDialog`.
Use the appearance button to change the look, language and brightness.
Enter `reserved` as the connection name to see a save refusal at its field.
Change the credential choice to see the password or file reference.

From this folder, add a desktop runner with
`flutter create --empty --platforms=windows,macos,linux .`, then run with
`flutter run -d windows` (or `macos` or `linux`). This gallery needs Rust
for guatiao's native library. The main gallery can run without it.
