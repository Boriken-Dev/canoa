#include <flutter/dart_project.h>
#include <flutter/flutter_engine.h>
#include <flutter/flutter_view_controller.h>
#include <windows.h>

#include <memory>
#include <string>

#include "flutter/generated_plugin_registrant.h"
#include "flutter_window.h"
#include "utils.h"

int APIENTRY wWinMain(_In_ HINSTANCE instance, _In_opt_ HINSTANCE prev,
                      _In_ wchar_t *command_line, _In_ int show_command) {
  // Attach to console when present (e.g., 'flutter run') or create a
  // new console when running with a debugger.
  if (!::AttachConsole(ATTACH_PARENT_PROCESS) && ::IsDebuggerPresent()) {
    CreateAndAttachConsole();
  }

  // Initialize COM, so that it is available for use in the library and/or
  // plugins.
  ::CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);

  flutter::DartProject project(L"data");

  std::vector<std::string> command_line_arguments =
      GetCommandLineArguments();

  project.set_dart_entrypoint_arguments(std::move(command_line_arguments));

  // CANEY_DESKTOP_MAIN=dart (or kept, hides): the engine alone, with no view; the app makes its main window in Dart (WindowsHost.run(mainWindow:)).
  wchar_t main_window[8] = {};
  const DWORD length =
      ::GetEnvironmentVariableW(L"CANEY_DESKTOP_MAIN", main_window, 8);
  if (length > 0 && length < 8 && (std::wstring(main_window) == L"dart" || std::wstring(main_window) == L"kept" || std::wstring(main_window) == L"hides")) {
    auto engine = std::make_shared<flutter::FlutterEngine>(project);
    RegisterPlugins(engine.get());
    if (!engine->Run()) {
      return EXIT_FAILURE;
    }
    ::MSG msg;
    while (::GetMessage(&msg, nullptr, 0, 0)) {
      ::TranslateMessage(&msg);
      ::DispatchMessage(&msg);
    }
    ::CoUninitialize();
    return EXIT_SUCCESS;
  }

  FlutterWindow window(project);
  Win32Window::Point origin(10, 10);
  // The check with a person at the lock has one text to show, and leaves the keyboard where it is.
  const bool one_text =
      ::GetEnvironmentVariableW(L"CANEY_DESKTOP_PERSON", nullptr, 0) > 0;
  Win32Window::Size size(one_text ? 640 : 1280, one_text ? 320 : 720);
  window.SetActivates(!one_text);
  if (!window.Create(L"caney_desktop_test", origin, size)) {
    return EXIT_FAILURE;
  }
  window.SetQuitOnClose(true);

  ::MSG msg;
  while (::GetMessage(&msg, nullptr, 0, 0)) {
    ::TranslateMessage(&msg);
    ::DispatchMessage(&msg);
  }

  ::CoUninitialize();
  return EXIT_SUCCESS;
}
