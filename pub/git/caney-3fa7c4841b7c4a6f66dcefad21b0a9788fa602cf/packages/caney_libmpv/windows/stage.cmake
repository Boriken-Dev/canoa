# Copies what the build hook staged, libmpv's import library and headers, to where media_kit_video's CMake looks.
# The hook's folder lies beside the package configuration: in the app, or in the workspace the app is part of.
get_filename_component(folder "${PROJECT_BUILD_DIR}" DIRECTORY)
while(NOT EXISTS "${folder}/.dart_tool/package_config.json")
  get_filename_component(above "${folder}" DIRECTORY)
  if(above STREQUAL folder)
    message(FATAL_ERROR "caney_libmpv: no .dart_tool/package_config.json above ${PROJECT_BUILD_DIR}")
  endif()
  set(folder "${above}")
endwhile()

set(staged "${folder}/.dart_tool/hooks_runner/shared/caney_libmpv/build/${PLATFORM}")
if(NOT EXISTS "${staged}/libmpv.dll.a")
  message(FATAL_ERROR "caney_libmpv: its build hook left nothing in ${staged}. Run flutter clean and build again.")
endif()
file(REMOVE_RECURSE "${TO}/include")
file(COPY "${staged}/libmpv.dll.a" "${staged}/include" DESTINATION "${TO}")
