# SPDX-FileCopyrightText: 2026 Brando Giuffrida
# SPDX-License-Identifier: GPL-3.0-or-later

# Tools to test Mica hands-off: screenshots, listing/commanding windows,
# simulated mouse and keyboard. They speak only standard Wayland protocols.

find_package(PkgConfig REQUIRED)
pkg_check_modules(TOOLS_WAYLAND_CLIENT REQUIRED IMPORTED_TARGET wayland-client)
if(MICA_BUILD_TOOLS)
    pkg_check_modules(TOOLS_XKBCOMMON REQUIRED IMPORTED_TARGET xkbcommon)
endif()
pkg_check_modules(TOOLS_ZLIB REQUIRED IMPORTED_TARGET zlib)
pkg_check_modules(TOOLS_WAYLAND_PROTOCOLS REQUIRED wayland-protocols)
pkg_get_variable(TOOLS_WAYLAND_PROTOCOLS_DIR wayland-protocols pkgdatadir)
find_program(WAYLAND_SCANNER NAMES wayland-scanner REQUIRED)

set(TOOLS_GENERATED_DIR ${CMAKE_CURRENT_BINARY_DIR}/protocols)
file(MAKE_DIRECTORY ${TOOLS_GENERATED_DIR})

# A protocol's header and client code, in a static library.
function(mica_client_protocol target xml name)
    set(header ${TOOLS_GENERATED_DIR}/${name}-client-protocol.h)
    set(code ${TOOLS_GENERATED_DIR}/${name}-protocol.c)
    add_custom_command(
        OUTPUT ${header} ${code}
        COMMAND ${WAYLAND_SCANNER} client-header ${xml} ${header}
        COMMAND ${WAYLAND_SCANNER} private-code ${xml} ${code}
        DEPENDS ${xml}
        COMMENT "Generating the ${name} client")
    add_library(${target} STATIC ${code} ${header})
    target_include_directories(${target} PUBLIC ${TOOLS_GENERATED_DIR})
    target_link_libraries(${target} PUBLIC PkgConfig::TOOLS_WAYLAND_CLIENT)
endfunction()

set(PROTOCOLS ${PROJECT_SOURCE_DIR}/protocols)

add_executable(mica-screen-dump mica-screen-dump.c)
target_link_libraries(mica-screen-dump PRIVATE mica-capture PkgConfig::TOOLS_ZLIB)
target_compile_options(mica-screen-dump PRIVATE -Wall -Wextra -Wno-unused-parameter)

# Frame-by-frame recordings for videos (scripts/record-before-after.py).
add_executable(mica-screen-record mica-screen-record.c)
target_link_libraries(mica-screen-record PRIVATE mica-capture)
target_compile_options(mica-screen-record PRIVATE -Wall -Wextra -Wno-unused-parameter)

if(MICA_BUILD_TOOLS)

add_executable(mica-capture-probe mica-capture-probe.c)
target_link_libraries(mica-capture-probe PRIVATE mica-capture)
target_compile_options(mica-capture-probe PRIVATE -Wall -Wextra -Wno-unused-parameter)

# Shares the screen like the portal, wf-recorder and grim
# (tests/functional/test_screen_sharing.py).
mica_client_protocol(proto-screencopy ${PROTOCOLS}/wlr-screencopy-unstable-v1.xml wlr-screencopy-unstable-v1)
add_executable(mica-share mica-share.c)
target_link_libraries(mica-share PRIVATE mica-capture proto-screencopy proto-xdg-shell)
target_compile_options(mica-share PRIVATE -Wall -Wextra -Wno-unused-parameter)

mica_client_protocol(proto-foreign-toplevel ${PROTOCOLS}/wlr-foreign-toplevel-management-unstable-v1.xml
    wlr-foreign-toplevel-management-unstable-v1)
mica_client_protocol(proto-virtual-pointer ${PROTOCOLS}/wlr-virtual-pointer-unstable-v1.xml
    wlr-virtual-pointer-unstable-v1)
mica_client_protocol(proto-virtual-keyboard ${PROTOCOLS}/virtual-keyboard-unstable-v1.xml
    virtual-keyboard-unstable-v1)
mica_client_protocol(proto-xdg-output
    ${TOOLS_WAYLAND_PROTOCOLS_DIR}/unstable/xdg-output/xdg-output-unstable-v1.xml
    xdg-output-unstable-v1)

mica_client_protocol(proto-xdg-shell ${TOOLS_WAYLAND_PROTOCOLS_DIR}/stable/xdg-shell/xdg-shell.xml xdg-shell)
mica_client_protocol(proto-viewporter ${TOOLS_WAYLAND_PROTOCOLS_DIR}/stable/viewporter/viewporter.xml viewporter)
mica_client_protocol(proto-fractional-scale
    ${TOOLS_WAYLAND_PROTOCOLS_DIR}/staging/fractional-scale/fractional-scale-v1.xml fractional-scale-v1)
mica_client_protocol(proto-xdg-decoration
    ${TOOLS_WAYLAND_PROTOCOLS_DIR}/unstable/xdg-decoration/xdg-decoration-unstable-v1.xml
    xdg-decoration-unstable-v1)

add_executable(mica-windows mica-windows.c)
target_link_libraries(mica-windows PRIVATE proto-foreign-toplevel)

add_executable(mica-input mica-input.c)
target_link_libraries(mica-input PRIVATE
    proto-virtual-pointer proto-virtual-keyboard proto-xdg-output PkgConfig::TOOLS_XKBCOMMON)

mica_client_protocol(proto-session-lock
    ${TOOLS_WAYLAND_PROTOCOLS_DIR}/staging/ext-session-lock/ext-session-lock-v1.xml ext-session-lock-v1)

# Test lock program: locks and unlocks by itself, without a password.
add_executable(mica-testlock mica-testlock.c)
target_link_libraries(mica-testlock PRIVATE proto-session-lock)

# Sharpness test client (scripts/test-sharpness.sh).
mica_client_protocol(proto-pointer-constraints
    ${TOOLS_WAYLAND_PROTOCOLS_DIR}/unstable/pointer-constraints/pointer-constraints-unstable-v1.xml
    pointer-constraints-unstable-v1)
add_executable(mica-pattern mica-pattern.c)
target_link_libraries(mica-pattern PRIVATE proto-xdg-shell proto-viewporter proto-fractional-scale
    proto-xdg-decoration proto-pointer-constraints proto-background-effect)

# Fake shell pieces (wallpaper, blurred taskbar) for tests without the Qt
# shell.
mica_client_protocol(proto-layer-shell ${PROTOCOLS}/wlr-layer-shell-unstable-v1.xml wlr-layer-shell-unstable-v1)
mica_client_protocol(proto-background-effect
    ${TOOLS_WAYLAND_PROTOCOLS_DIR}/staging/ext-background-effect/ext-background-effect-v1.xml ext-background-effect-v1)
add_executable(mica-panel mica-panel.c)
target_link_libraries(mica-panel PRIVATE proto-layer-shell proto-background-effect proto-xdg-shell)

# Output configuration like Settings > Display, without wlr-randr.
mica_client_protocol(proto-output-management ${PROTOCOLS}/wlr-output-management-unstable-v1.xml
    wlr-output-management-unstable-v1)
add_executable(mica-randr mica-randr.c)
target_link_libraries(mica-randr PRIVATE proto-output-management mica-alloc)

# An X11 app (through Xwayland) for the X11 window tests.
pkg_check_modules(TOOLS_XCB IMPORTED_TARGET xcb)
if(TOOLS_XCB_FOUND)
    add_executable(mica-x11 mica-x11.c)
    target_link_libraries(mica-x11 PRIVATE PkgConfig::TOOLS_XCB)
    target_compile_options(mica-x11 PRIVATE -Wall -Wextra -Wno-unused-parameter)
endif()
# An X11 app that shows its frames with Present, like games, for the flip test.
pkg_check_modules(TOOLS_XCB_PRESENT IMPORTED_TARGET xcb xcb-present xcb-xfixes)
if(TOOLS_XCB_PRESENT_FOUND)
    add_executable(mica-x11-present mica-x11-present.c)
    target_link_libraries(mica-x11-present PRIVATE PkgConfig::TOOLS_XCB_PRESENT)
    target_compile_options(mica-x11-present PRIVATE -Wall -Wextra -Wno-unused-parameter)
endif()

# An app with a slow GPU (tests/functional/test_ready.py): a Vulkan compute job
# stands in for rendering and its fence comes late.
if(MICA_BUILD_GPU_TEST_TOOLS)
pkg_check_modules(TOOLS_VULKAN REQUIRED IMPORTED_TARGET vulkan)
pkg_check_modules(TOOLS_GBM REQUIRED IMPORTED_TARGET gbm)
pkg_check_modules(TOOLS_DRM REQUIRED IMPORTED_TARGET libdrm)
find_program(TOOLS_GLSLC NAMES glslc REQUIRED)
mica_client_protocol(proto-linux-dmabuf
    ${TOOLS_WAYLAND_PROTOCOLS_DIR}/stable/linux-dmabuf/linux-dmabuf-v1.xml linux-dmabuf-v1)
mica_client_protocol(proto-linux-drm-syncobj
    ${TOOLS_WAYLAND_PROTOCOLS_DIR}/staging/linux-drm-syncobj/linux-drm-syncobj-v1.xml linux-drm-syncobj-v1)
set(TOOLS_SHADER ${CMAKE_CURRENT_BINARY_DIR}/shaders/slow.comp.spv.inc)
add_custom_command(
    OUTPUT ${TOOLS_SHADER}
    COMMAND ${CMAKE_COMMAND} -E make_directory ${CMAKE_CURRENT_BINARY_DIR}/shaders
    COMMAND ${TOOLS_GLSLC} --target-env=vulkan1.3 -O -mfmt=num -o ${TOOLS_SHADER}
        ${CMAKE_CURRENT_SOURCE_DIR}/shaders/slow.comp
    DEPENDS ${CMAKE_CURRENT_SOURCE_DIR}/shaders/slow.comp
    COMMENT "Compilo lo shader di mica-slowgpu")
add_executable(mica-slowgpu mica-slowgpu.c ${TOOLS_SHADER})
target_include_directories(mica-slowgpu PRIVATE ${CMAKE_CURRENT_BINARY_DIR}/shaders)
target_link_libraries(mica-slowgpu PRIVATE proto-xdg-shell proto-linux-dmabuf proto-linux-drm-syncobj
    PkgConfig::TOOLS_VULKAN PkgConfig::TOOLS_GBM PkgConfig::TOOLS_DRM)
endif()

# A client with buffers above the upload budget or the device's image limit
# (tests/functional/test_uploads.py).
if(MICA_BUILD_GPU_TEST_TOOLS)
add_executable(mica-bigbuffer mica-bigbuffer.c)
target_link_libraries(mica-bigbuffer PRIVATE proto-xdg-shell proto-viewporter proto-linux-dmabuf
    PkgConfig::TOOLS_GBM PkgConfig::TOOLS_DRM)
target_compile_options(mica-bigbuffer PRIVATE -Wall -Wextra -Wno-unused-parameter)

# A layer surface hidden and shown again while a frame is held by its acquire
# point (tests/functional/test_layers.py, issue #361).
add_executable(mica-layer-remap mica-layer-remap.c)
target_link_libraries(mica-layer-remap PRIVATE proto-layer-shell proto-xdg-shell proto-linux-dmabuf proto-linux-drm-syncobj
    PkgConfig::TOOLS_GBM PkgConfig::TOOLS_DRM)
target_compile_options(mica-layer-remap PRIVATE -Wall -Wextra -Wno-unused-parameter)
endif()

foreach(tool mica-windows mica-input mica-pattern mica-testlock mica-panel mica-randr)
    target_compile_options(${tool} PRIVATE -Wall -Wextra -Wno-unused-parameter)
endforeach()
if(MICA_BUILD_GPU_TEST_TOOLS)
    target_compile_options(mica-slowgpu PRIVATE -Wall -Wextra -Wno-unused-parameter)
endif()

endif() # MICA_BUILD_TOOLS
