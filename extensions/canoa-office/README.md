# canoa-office

Canoa's COM add-in for classic desktop Office on Windows: a DLL that Word, Excel, PowerPoint and Outlook load in their own
process. It is not published. The crate is empty on other platforms.

It offers three things Office asks every COM add-in for:

- `IDTExtensibility2`, the add-in contract: Office tells the add-in it was connected, disconnected and started.
- `IRibbonExtensibility`: one ribbon tab, Canoa, with one button (Canoa's mark) that shows or hides the task pane.
- `ICustomTaskPaneConsumer`: Office hands the add-in the factory that makes task panes. The pane hosts an ActiveX control the
  DLL also provides; its window is empty for now.

The new Outlook for Windows and Office on the web run web add-ins only (see `clients/office`); a COM add-in loads in classic
desktop Office alone.

## Registering

`tools/office_addin.ps1` writes the per-user registration, and removes exactly what it wrote. Nothing is written outside
`HKCU`, so no administrator rights are needed. Run it with the Office applications closed:

```powershell
pwsh extensions/canoa-office/tools/office_addin.ps1 add -Dll <path>\canoa_office.dll -Apps Word
pwsh extensions/canoa-office/tools/office_addin.ps1 status -Dll <path>\canoa_office.dll -Apps Word
pwsh extensions/canoa-office/tools/office_addin.ps1 remove -Dll <path>\canoa_office.dll -Apps Word
```

The DLL must match the application: a 64-bit Office loads an x64 or ARM64EC DLL (an ARM64 one only on a 64-bit ARM Office), a
32-bit Office an x86 one.

## Log

Each event Office sends the add-in appends one line of metadata (time, process, architecture, event; never content) to
`%LOCALAPPDATA%\Canoa\office-addin.log`, or to the file `CANOA_OFFICE_LOG` names.

## The chat in the pane

The pane's window hosts a WebView2 control (the runtime Windows ships) showing Canoa's chat-only page from the host on this
computer. The add-in finds the host through its door in Canoa's home, starting `canoa` first when none answers; no address is set
anywhere. The host must serve its web app for the add-in: `[host.web]` with `office = true` and `office_local = true` in
canoa.cfg. Each Office window gets its own pane on its first click, and the chat lists the sessions that belong to the open
document or mail conversation first.

## The application's tools

While Word, Excel, PowerPoint or Outlook runs with the add-in loaded, the add-in offers that application to Canoa as a set of
tools, `canoa-word`, `canoa-excel`, `canoa-powerpoint` or `canoa-outlook`, which any session of Canoa can use (a session started
by the Canoa app or by a program paired with it), not only the chat in the pane. Reading the open message, document, workbook or
slides needs only what Canoa's permissions grant. Changing something (typing into a document, writing cells, saving a draft,
opening a reply form) and sending (`outlook_send_draft`, the only tool that sends) put a question to the person in a message box
in Office each time, and a No, or no answer in two minutes, changes nothing. Nothing is offered unless `[host.web]` in canoa.cfg has
`office = true` and `office_local = true`, and when the application closes its tools go with it.
