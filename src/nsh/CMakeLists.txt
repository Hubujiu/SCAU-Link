if(NOT MSVC OR NOT CMAKE_VS_PLATFORM_NAME STREQUAL "x64")
  message(FATAL_ERROR "The NSH desktop needs the x64 Visual Studio generator.")
endif()

find_program(SCAU_NSH_CARGO cargo REQUIRED)
set(rust_target x86_64-pc-windows-msvc)
set(SCAU_NSH_CARGO_TARGET_DIR "${CMAKE_BINARY_DIR}/rust" CACHE PATH "Cargo artifacts for the NSH desktop")
set(rust_library "${SCAU_NSH_CARGO_TARGET_DIR}/${rust_target}/release/scau_nsh.lib")
file(GLOB_RECURSE rust_sources CONFIGURE_DEPENDS "${CMAKE_CURRENT_SOURCE_DIR}/src/*.rs")
file(GLOB kubai_icons CONFIGURE_DEPENDS "${PROJECT_SOURCE_DIR}/assets/kubai/*.svg")
file(GLOB tray_icons CONFIGURE_DEPENDS "${PROJECT_SOURCE_DIR}/assets/tray-*.uri")
add_custom_command(
  OUTPUT "${rust_library}"
  COMMAND "${CMAKE_COMMAND}" -E env CARGO_NET_GIT_FETCH_WITH_CLI=true "SCAU_APP_VERSION=${PROJECT_VERSION}"
          "${SCAU_NSH_CARGO}" build --locked --release --target "${rust_target}"
          --target-dir "${SCAU_NSH_CARGO_TARGET_DIR}" --manifest-path "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml"
  DEPENDS Cargo.toml Cargo.lock "${PROJECT_SOURCE_DIR}/assets/app-icon.svg" "${PROJECT_SOURCE_DIR}/CMakeLists.txt" ${rust_sources} ${kubai_icons} ${tray_icons}
  VERBATIM)
add_custom_target(scau-nsh-rust-build DEPENDS "${rust_library}")
add_library(scau_nsh_rust STATIC IMPORTED)
set_target_properties(scau_nsh_rust PROPERTIES IMPORTED_LOCATION "${rust_library}")
add_dependencies(scau_nsh_rust scau-nsh-rust-build)

target_link_libraries(scau-link PRIVATE scau_nsh_rust ws2_32 advapi32 bcrypt ntdll userenv)
