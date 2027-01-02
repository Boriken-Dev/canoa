# The plugin does nothing as the app runs; hook/build.dart brings libmpv-2.dll. Its part here is what media_kit_video's
# CMake reads in the app's build folder: libmpv's import library and headers in libmpv/, ANGLE in ANGLE/. It is configured
# before media_kit_video, by its name.
cmake_minimum_required(VERSION 3.18)

set(PROJECT_NAME "caney_libmpv")
project(${PROJECT_NAME} LANGUAGES CXX)

set(PLUGIN_NAME "caney_libmpv_plugin")

set(angle_libraries "")

# x86-64 alone: there is no ANGLE here for Arm64, where media_kit_video then builds without its picture.
if(FLUTTER_TARGET_PLATFORM STREQUAL "windows-x64")
  # media_kit_video is built with video output only where it finds this.
  option(MEDIA_KIT_LIBS_AVAILABLE "package:media_kit libraries are available." ON)

  # ANGLE as media_kit_libs_windows_video takes it, fetched at configure time.
  set(angle_archive "${CMAKE_BINARY_DIR}/ANGLE.7z")
  set(angle "${CMAKE_BINARY_DIR}/ANGLE")
  file(DOWNLOAD
    "https://github.com/alexmercerind/flutter-windows-ANGLE-OpenGL-ES/releases/download/v1.0.1/ANGLE.7z"
    "${angle_archive}"
    EXPECTED_HASH SHA256=cc5911bb15d596fd5a2b362613ad35b7093b427117269a7359054a65746a5f9a
  )
  if(NOT EXISTS "${angle}/lib/libEGL.dll.lib")
    file(ARCHIVE_EXTRACT INPUT "${angle_archive}" DESTINATION "${angle}")
  endif()
  set(angle_libraries
    "${angle}/d3dcompiler_47.dll"
    "${angle}/libEGL.dll"
    "${angle}/libGLESv2.dll"
  )

  # The hook runs within flutter_assemble; what it staged is copied before anything that links with Flutter's wrapper.
  add_custom_target(caney_libmpv_stage
    COMMAND "${CMAKE_COMMAND}"
      "-DPROJECT_BUILD_DIR=${PROJECT_BUILD_DIR}"
      "-DPLATFORM=${FLUTTER_TARGET_PLATFORM}"
      "-DTO=${CMAKE_BINARY_DIR}/libmpv"
      -P "${CMAKE_CURRENT_SOURCE_DIR}/stage.cmake"
    VERBATIM
  )
  add_dependencies(caney_libmpv_stage flutter_assemble)
  add_dependencies(flutter_wrapper_plugin caney_libmpv_stage)
endif()

add_library(${PLUGIN_NAME} SHARED
  "caney_libmpv_plugin_c_api.cpp"
)
apply_standard_settings(${PLUGIN_NAME})
set_target_properties(${PLUGIN_NAME} PROPERTIES CXX_VISIBILITY_PRESET hidden)
target_compile_definitions(${PLUGIN_NAME} PRIVATE FLUTTER_PLUGIN_IMPL)
target_include_directories(${PLUGIN_NAME} INTERFACE "${CMAKE_CURRENT_SOURCE_DIR}/include")
target_link_libraries(${PLUGIN_NAME} PRIVATE flutter flutter_wrapper_plugin)

set(caney_libmpv_bundled_libraries ${angle_libraries} PARENT_SCOPE)
