# SPDX-FileCopyrightText: 2026 Brando Giuffrida
# SPDX-License-Identifier: GPL-3.0-or-later

find_package(PkgConfig REQUIRED)

# wlroots changes API at every minor version and installs a pkg-config file
# with the version in its name. Mica is written for 0.20 (sway 1.12's); with
# -DMICA_WLROOTS=wlroots-0.19 it should also build against 0.19.
set(MICA_WLROOTS "wlroots-0.20" CACHE STRING "pkg-config name of wlroots")

pkg_check_modules(WLROOTS REQUIRED IMPORTED_TARGET ${MICA_WLROOTS})
pkg_check_modules(WAYLAND_SERVER REQUIRED IMPORTED_TARGET wayland-server)
pkg_check_modules(XKBCOMMON REQUIRED IMPORTED_TARGET xkbcommon)
pkg_check_modules(PIXMAN REQUIRED IMPORTED_TARGET pixman-1)
pkg_check_modules(LIBINPUT REQUIRED IMPORTED_TARGET libinput)
# Mica's renderer (docs/renderer.md): Vulkan, output buffers with GBM.
pkg_check_modules(VULKAN REQUIRED IMPORTED_TARGET vulkan>=1.4)
pkg_check_modules(GBM REQUIRED IMPORTED_TARGET gbm)
pkg_check_modules(LIBDRM REQUIRED IMPORTED_TARGET libdrm)
# The compositor's text (window titles): KDE's fonts through fontconfig.
pkg_check_modules(FONTS REQUIRED IMPORTED_TARGET freetype2 harfbuzz fontconfig)
# App icons in the title bar (SVG): optional, without it no icons.
pkg_check_modules(RSVG IMPORTED_TARGET librsvg-2.0 cairo)
# The X11 window manager connection (xwayland.c), when wlroots has Xwayland.
pkg_check_modules(XCB IMPORTED_TARGET xcb)
find_program(GLSLC NAMES glslc REQUIRED)
pkg_check_modules(WAYLAND_PROTOCOLS REQUIRED wayland-protocols>=1.32)
pkg_get_variable(WAYLAND_PROTOCOLS_DIR wayland-protocols pkgdatadir)
find_program(WAYLAND_SCANNER NAMES wayland-scanner REQUIRED)

# Some wlroots headers include the protocols' "server" headers. With wlroots
# 0.19 every compositor must generate them itself; 0.20 installs some, but
# generating them here (as sway does) works with both.
set(MICA_GENERATED_DIR ${CMAKE_CURRENT_BINARY_DIR}/protocols)
file(MAKE_DIRECTORY ${MICA_GENERATED_DIR})
set(MICA_PROTOCOL_HEADERS)

function(mica_server_protocol xml name)
    set(header ${MICA_GENERATED_DIR}/${name}-protocol.h)
    add_custom_command(
        OUTPUT ${header}
        COMMAND ${WAYLAND_SCANNER} server-header ${xml} ${header}
        DEPENDS ${xml}
        COMMENT "Generating ${name}-protocol.h")
    list(APPEND MICA_PROTOCOL_HEADERS ${header})
    set(MICA_PROTOCOL_HEADERS ${MICA_PROTOCOL_HEADERS} PARENT_SCOPE)
endfunction()

mica_server_protocol(${WAYLAND_PROTOCOLS_DIR}/stable/xdg-shell/xdg-shell.xml xdg-shell)
mica_server_protocol(${WAYLAND_PROTOCOLS_DIR}/staging/cursor-shape/cursor-shape-v1.xml cursor-shape-v1)
mica_server_protocol(${PROJECT_SOURCE_DIR}/protocols/wlr-layer-shell-unstable-v1.xml
    wlr-layer-shell-unstable-v1)

# Protocols implemented by Mica need interface code, including the output
# capture adapter and its referenced foreign-toplevel interface.
set(MICA_OWN_PROTOCOL_SOURCES)
function(mica_own_protocol xml name)
    set(header ${MICA_GENERATED_DIR}/${name}-protocol.h)
    set(code ${MICA_GENERATED_DIR}/${name}-protocol.c)
    add_custom_command(
        OUTPUT ${header} ${code}
        COMMAND ${WAYLAND_SCANNER} server-header ${xml} ${header}
        COMMAND ${WAYLAND_SCANNER} private-code ${xml} ${code}
        DEPENDS ${xml}
        COMMENT "Generating the ${name} server")
    list(APPEND MICA_OWN_PROTOCOL_SOURCES ${header} ${code})
    set(MICA_OWN_PROTOCOL_SOURCES ${MICA_OWN_PROTOCOL_SOURCES} PARENT_SCOPE)
endfunction()

mica_own_protocol(${WAYLAND_PROTOCOLS_DIR}/staging/ext-background-effect/ext-background-effect-v1.xml
    ext-background-effect-v1)
mica_own_protocol(${PROJECT_SOURCE_DIR}/protocols/mica-output-preview-v1.xml mica-output-preview-v1)
mica_own_protocol(${WAYLAND_PROTOCOLS_DIR}/staging/ext-image-capture-source/ext-image-capture-source-v1.xml
    ext-image-capture-source-v1)
mica_own_protocol(${WAYLAND_PROTOCOLS_DIR}/staging/ext-foreign-toplevel-list/ext-foreign-toplevel-list-v1.xml
    ext-foreign-toplevel-list-v1)
# Xwayland's own xdg-output: the outputs in pixels (x11_root.c).
mica_own_protocol(${WAYLAND_PROTOCOLS_DIR}/unstable/xdg-output/xdg-output-unstable-v1.xml
    xdg-output-unstable-v1)

# Client side, to talk to the host compositor when Mica runs in a window
# (nested.c).
pkg_check_modules(WAYLAND_CLIENT REQUIRED IMPORTED_TARGET wayland-client)
set(MICA_CLIENT_PROTOCOL_SOURCES)
function(mica_client_protocol xml name)
    set(header ${MICA_GENERATED_DIR}/${name}-client-protocol.h)
    set(code ${MICA_GENERATED_DIR}/${name}-protocol.c)
    add_custom_command(
        OUTPUT ${header} ${code}
        COMMAND ${WAYLAND_SCANNER} client-header ${xml} ${header}
        COMMAND ${WAYLAND_SCANNER} private-code ${xml} ${code}
        DEPENDS ${xml}
        COMMENT "Generating the ${name} client")
    list(APPEND MICA_CLIENT_PROTOCOL_SOURCES ${header} ${code})
    set(MICA_CLIENT_PROTOCOL_SOURCES ${MICA_CLIENT_PROTOCOL_SOURCES} PARENT_SCOPE)
endfunction()

mica_client_protocol(${WAYLAND_PROTOCOLS_DIR}/stable/viewporter/viewporter.xml viewporter)
mica_client_protocol(${WAYLAND_PROTOCOLS_DIR}/staging/fractional-scale/fractional-scale-v1.xml fractional-scale-v1)
mica_client_protocol(${WAYLAND_PROTOCOLS_DIR}/unstable/keyboard-shortcuts-inhibit/keyboard-shortcuts-inhibit-unstable-v1.xml
    keyboard-shortcuts-inhibit-unstable-v1)

# Shaders: GLSL -> SPIR-V during the build, included in the executable as a
# list of numbers ("name.spv.inc", to put inside a uint32_t array).
set(MICA_SHADER_DIR ${CMAKE_CURRENT_BINARY_DIR}/shaders)
file(MAKE_DIRECTORY ${MICA_SHADER_DIR})
set(MICA_SHADERS)
foreach(shader quad.vert texture.frag rect.frag shadow.frag blur_down.frag blur_up.frag blur_mix.frag)
    set(source ${CMAKE_CURRENT_SOURCE_DIR}/src/render/shaders/${shader})
    set(output ${MICA_SHADER_DIR}/${shader}.spv.inc)
    add_custom_command(
        OUTPUT ${output}
        COMMAND ${GLSLC} --target-env=vulkan1.4 -O -mfmt=num -o ${output} ${source}
        DEPENDS ${source} ${CMAKE_CURRENT_SOURCE_DIR}/src/render/shaders/push.glsl
            ${CMAKE_CURRENT_SOURCE_DIR}/src/render/shaders/shape.glsl
        COMMENT "Compilo lo shader ${shader}")
    list(APPEND MICA_SHADERS ${output})
endforeach()

# The modules without wlroots or a GPU (pure logic, covered by the tests):
# shared by the compositor and the tests.
add_library(mica-pure STATIC
    src/backlight_choice.c
    src/brightness_model.c
    src/buffer.c
    src/color.c
    src/config.c
    src/diagnostics.c
    src/frame_clock.c
    src/geometry.c
    src/legacy_names.c
    src/motion.c
    src/output_config.c
    src/output_key.c
    src/path_security.c
    src/sun.c
    src/sync.c
    src/util.c
    src/x11_space.c)
target_include_directories(mica-pure PUBLIC ${CMAKE_CURRENT_SOURCE_DIR}/src)
target_compile_definitions(mica-pure PUBLIC _GNU_SOURCE)
target_compile_options(mica-pure PRIVATE -Wall -Wextra -Wno-unused-parameter)
set_target_properties(mica-pure PROPERTIES C_STANDARD 17 C_STANDARD_REQUIRED ON C_EXTENSIONS OFF)
find_library(MATH_LIBRARY m)
if(MATH_LIBRARY)
    target_link_libraries(mica-pure PUBLIC ${MATH_LIBRARY})
endif()

add_executable(mica-compositor
    src/a11y.c
    src/error_screen.c
    src/bindings.c
    src/bluetooth.c
    src/brightness.c
    src/command.c
    src/decoration.c
    src/focus.c
    src/icons.c
    src/input.c
    src/interact.c
    src/keyboard.c
    src/layer.c
    src/lock.c
    src/main.c
    src/nested.c
    src/output.c
    src/output_manager.c
    src/output_preview.c
    src/popup.c
    src/polkit.c
    src/process.c
    src/server.c
    src/session.c
    src/shell.c
    src/snap.c
    src/snapshot.c
    src/supervisor.c
    src/supervisor_children.c
    src/switcher.c
    src/text.c
    src/updates.c
    src/view.c
    src/workspace.c
    src/x11_root.c
    src/xwayland.c
    src/render/allocator.c
    src/render/formats.c
    src/render/pass.c
    src/render/pixel_buffer.c
    src/render/renderer.c
    src/render/wait_arrays.c
    src/render/texture.c
    src/render/vulkan.c
    src/scene/capture.c
    src/scene/output_capture.c
    src/scene/effects.c
    src/scene/frame.c
    src/scene/ready.c
    src/scene/scene.c
    src/scene/surface.c
    ${MICA_SHADERS}
    ${MICA_PROTOCOL_HEADERS}
    ${MICA_CLIENT_PROTOCOL_SOURCES}
    ${MICA_OWN_PROTOCOL_SOURCES})

target_include_directories(mica-compositor PRIVATE
    ${MICA_GENERATED_DIR} ${MICA_SHADER_DIR} ${CMAKE_CURRENT_SOURCE_DIR}/src)
target_compile_definitions(mica-compositor PRIVATE WLR_USE_UNSTABLE
    MICA_LIBEXECDIR="${CMAKE_INSTALL_FULL_LIBEXECDIR}")
# With Vulkan, structs are initialized naming only the fields needed (the
# others are zero): the warning about omitted fields would be noise.
target_compile_options(mica-compositor PRIVATE -Wall -Wextra -Wno-unused-parameter
    -Wno-missing-field-initializers)
set_target_properties(mica-compositor PROPERTIES C_STANDARD 17 C_STANDARD_REQUIRED ON C_EXTENSIONS OFF)
# logind lock hints are best-effort when libsystemd is available.
pkg_check_modules(MICA_LOCK_SYSTEMD IMPORTED_TARGET libsystemd)
if(MICA_LOCK_SYSTEMD_FOUND)
    target_compile_definitions(mica-compositor PRIVATE MICA_HAVE_SYSTEMD_LOCK_HINT=1)
    target_link_libraries(mica-compositor PRIVATE PkgConfig::MICA_LOCK_SYSTEMD)
endif()

target_link_libraries(mica-compositor PRIVATE
    mica-pure
    PkgConfig::WLROOTS
    PkgConfig::WAYLAND_SERVER
    PkgConfig::WAYLAND_CLIENT
    PkgConfig::XKBCOMMON
    PkgConfig::PIXMAN
    PkgConfig::LIBINPUT
    PkgConfig::VULKAN
    PkgConfig::GBM
    PkgConfig::LIBDRM
    PkgConfig::FONTS)
if(XCB_FOUND)
    target_link_libraries(mica-compositor PRIVATE PkgConfig::XCB)
endif()
if(RSVG_FOUND)
    target_link_libraries(mica-compositor PRIVATE PkgConfig::RSVG)
    target_compile_definitions(mica-compositor PRIVATE MICA_HAVE_RSVG=1)
else()
    message(STATUS "librsvg not found: the title bar will have no icons")
endif()

install(TARGETS mica-compositor RUNTIME DESTINATION ${CMAKE_INSTALL_BINDIR})

# The compositor tests (ctest), without a GPU or wlroots: frame timing, curves,
# sharpness geometry, color, sun, settings. They need GoogleTest (the gtest
# package) and the test tools enabled.
if(MICA_BUILD_TOOLS)
    add_executable(mica-device-loss-policy-test tests/device_loss_policy_test.c)
    target_include_directories(mica-device-loss-policy-test PRIVATE src)
    set_target_properties(mica-device-loss-policy-test PROPERTIES C_STANDARD 17 C_STANDARD_REQUIRED ON)
    target_compile_options(mica-device-loss-policy-test PRIVATE -Wall -Wextra -Werror)
    add_test(NAME compositor.device-loss-policy COMMAND mica-device-loss-policy-test)

    # Run the production vkCreateDevice/mica_vulkan_create error path against
    # deterministic entry-point stubs, without opening a GPU or Wayland session.
    add_executable(mica-vulkan-device-init-test tests/vulkan_device_init_test.c src/render/formats.c)
    target_include_directories(mica-vulkan-device-init-test PRIVATE src)
    target_compile_definitions(mica-vulkan-device-init-test PRIVATE WLR_USE_UNSTABLE)
    target_compile_options(mica-vulkan-device-init-test PRIVATE -ffunction-sections -fdata-sections
        -Wall -Wextra -Wno-unused-parameter -Wno-missing-field-initializers)
    target_link_options(mica-vulkan-device-init-test PRIVATE -Wl,--gc-sections)
    target_link_libraries(mica-vulkan-device-init-test PRIVATE mica-pure PkgConfig::VULKAN
        PkgConfig::WLROOTS PkgConfig::WAYLAND_SERVER PkgConfig::LIBDRM)
    set_target_properties(mica-vulkan-device-init-test PROPERTIES C_STANDARD 17
        C_STANDARD_REQUIRED ON C_EXTENSIONS OFF)
    add_test(NAME compositor.vulkan-device-init COMMAND mica-vulkan-device-init-test)

    # GPU-free policy test: verifies that the cursor-specific flags cannot
    # leak into ordinary output/capture allocations.
    add_executable(mica-cursor-policy-test tests/cursor_policy_test.c)
    target_include_directories(mica-cursor-policy-test PRIVATE src)
    target_compile_definitions(mica-cursor-policy-test PRIVATE WLR_USE_UNSTABLE)
    target_link_libraries(mica-cursor-policy-test PRIVATE PkgConfig::GBM PkgConfig::LIBDRM PkgConfig::WLROOTS)
    target_compile_options(mica-cursor-policy-test PRIVATE -Wall -Wextra -Werror)
    set_target_properties(mica-cursor-policy-test PROPERTIES C_STANDARD 17 C_STANDARD_REQUIRED ON)
    add_test(NAME compositor.cursor-policy COMMAND mica-cursor-policy-test)

    # Exercise the actual display protocol and watchdog without Vulkan/DRM.
    add_executable(mica-display-test-server
        ${PROJECT_SOURCE_DIR}/settings/tests/display_server.c
        src/output_manager.c src/output_preview.c ${MICA_OWN_PROTOCOL_SOURCES})
    target_include_directories(mica-display-test-server PRIVATE src ${MICA_GENERATED_DIR})
    target_compile_definitions(mica-display-test-server PRIVATE WLR_USE_UNSTABLE
        MICA_OUTPUT_PREVIEW_TIMEOUT_MS=1200)
    target_compile_options(mica-display-test-server PRIVATE -Wall -Wextra -Wno-unused-parameter)
    target_link_libraries(mica-display-test-server PRIVATE mica-pure PkgConfig::WLROOTS
        PkgConfig::WAYLAND_SERVER)

    # CPU scene comparison, using the actual private frame function. Discard
    # unrelated rendering sections so these tools need no compositor or GPU.
    set(MICA_SCENE_DIFF_REFERENCE "" CACHE FILEPATH
        "Optional compatible frame.c from a prior revision, for scene-diff benchmarking")
    set(diff_drivers mica-scene-diff-driver)
    set(diff_targets mica-scene-diff-bench mica-scene-diff-test)
    if(MICA_SCENE_DIFF_REFERENCE)
        list(APPEND diff_drivers mica-scene-diff-reference-driver)
        list(APPEND diff_targets mica-scene-diff-reference)
    endif()
    foreach(driver IN LISTS diff_drivers)
        add_library(${driver} OBJECT tests/frame_diff_driver.c ${MICA_PROTOCOL_HEADERS})
        target_include_directories(${driver} PRIVATE src ${MICA_GENERATED_DIR})
        target_compile_definitions(${driver} PRIVATE WLR_USE_UNSTABLE)
        target_compile_options(${driver} PRIVATE -ffunction-sections -fdata-sections
            -Wall -Wextra -Wno-unused-parameter -Wno-missing-field-initializers)
        target_link_libraries(${driver} PRIVATE mica-pure PkgConfig::WLROOTS
            PkgConfig::WAYLAND_SERVER PkgConfig::PIXMAN)
        set_target_properties(${driver} PROPERTIES C_STANDARD 17 C_STANDARD_REQUIRED ON C_EXTENSIONS OFF)
    endforeach()
    if(MICA_SCENE_DIFF_REFERENCE)
        get_filename_component(diff_reference "${MICA_SCENE_DIFF_REFERENCE}" ABSOLUTE)
        target_compile_definitions(mica-scene-diff-reference-driver PRIVATE MICA_FRAME_SOURCE="${diff_reference}")
    endif()
    foreach(target IN LISTS diff_targets)
        set(driver mica-scene-diff-driver)
        if(target STREQUAL "mica-scene-diff-reference")
            set(driver mica-scene-diff-reference-driver)
        endif()
        add_executable(${target} tests/frame_diff_bench.c $<TARGET_OBJECTS:${driver}>)
        target_include_directories(${target} PRIVATE src)
        target_compile_definitions(${target} PRIVATE WLR_USE_UNSTABLE)
        target_compile_options(${target} PRIVATE -Wall -Wextra)
        target_link_options(${target} PRIVATE -Wl,--gc-sections)
        target_link_libraries(${target} PRIVATE mica-pure PkgConfig::WLROOTS
            PkgConfig::WAYLAND_SERVER PkgConfig::PIXMAN)
        set_target_properties(${target} PROPERTIES C_STANDARD 17 C_STANDARD_REQUIRED ON C_EXTENSIONS OFF)
    endforeach()
    target_compile_definitions(mica-scene-diff-test PRIVATE MICA_DIFF_ALLOCATION_TEST)
    target_link_options(mica-scene-diff-test PRIVATE -Wl,--wrap=calloc -Wl,--wrap=realloc -Wl,--wrap=free)
    add_test(NAME compositor.scene-diff COMMAND mica-scene-diff-test --test)

    # The locker recovery state machine must be exercised on CPU-only CI.
    add_executable(mica-lock-retry-test tests/lock_retry_policy_test.c)
    target_include_directories(mica-lock-retry-test PRIVATE ${CMAKE_CURRENT_SOURCE_DIR}/src)
    set_target_properties(mica-lock-retry-test PROPERTIES C_STANDARD 17 C_STANDARD_REQUIRED ON)
    target_compile_options(mica-lock-retry-test PRIVATE -Wall -Wextra -Werror)
    add_test(NAME compositor.lock-retry-policy COMMAND mica-lock-retry-test)

    # CPU-only Vulkan wait-array tests: force failure of either realloc and
    # verify independent capacities and steady-state allocation reuse.
    add_executable(mica-wait-arrays-oom-test
        tests/wait_arrays_oom_test.c src/render/wait_arrays.c)
    target_include_directories(mica-wait-arrays-oom-test PRIVATE src)
    target_compile_options(mica-wait-arrays-oom-test PRIVATE -Wall -Wextra -Werror)
    target_link_options(mica-wait-arrays-oom-test PRIVATE -Wl,--wrap=realloc)
    target_link_libraries(mica-wait-arrays-oom-test PRIVATE mica-pure PkgConfig::VULKAN)
    set_target_properties(mica-wait-arrays-oom-test PROPERTIES C_STANDARD 17 C_STANDARD_REQUIRED ON)
    add_test(NAME compositor.wait-arrays-oom COMMAND mica-wait-arrays-oom-test)

    # Production readback helpers: packed alpha, untouched padding and Vulkan
    # allocation/map failures, with Vulkan entry points stubbed instead of a GPU.
    add_executable(mica-readback-test tests/readback_test.c src/render/formats.c
        src/render/wait_arrays.c ${MICA_SHADERS})
    target_include_directories(mica-readback-test PRIVATE src ${MICA_SHADER_DIR} ${MICA_GENERATED_DIR})
    target_compile_definitions(mica-readback-test PRIVATE WLR_USE_UNSTABLE _POSIX_C_SOURCE=200809L)
    target_compile_options(mica-readback-test PRIVATE -ffunction-sections -fdata-sections
        -Wall -Wextra -Wno-unused-parameter -Wno-missing-field-initializers)
    target_link_options(mica-readback-test PRIVATE -Wl,--gc-sections)
    target_link_libraries(mica-readback-test PRIVATE mica-pure PkgConfig::WLROOTS
        PkgConfig::VULKAN PkgConfig::WAYLAND_SERVER PkgConfig::LIBDRM PkgConfig::PIXMAN)
    set_target_properties(mica-readback-test PROPERTIES C_STANDARD 17 C_STANDARD_REQUIRED ON C_EXTENSIONS OFF)
    add_test(NAME compositor.readback COMMAND mica-readback-test)

    # Real output-source damage/idle policy with GPU work replaced by terminal
    # frame notifications; no private wlroots session state is accessed.
    add_executable(mica-capture-damage-test tests/capture_damage_test.c ${MICA_OWN_PROTOCOL_SOURCES})
    target_include_directories(mica-capture-damage-test PRIVATE src ${MICA_GENERATED_DIR})
    target_compile_definitions(mica-capture-damage-test PRIVATE WLR_USE_UNSTABLE _POSIX_C_SOURCE=200809L)
    target_compile_options(mica-capture-damage-test PRIVATE -ffunction-sections -fdata-sections
        -Wall -Wextra -Wno-unused-parameter)
    target_link_options(mica-capture-damage-test PRIVATE -Wl,--gc-sections)
    target_link_libraries(mica-capture-damage-test PRIVATE PkgConfig::WLROOTS
        PkgConfig::WAYLAND_SERVER PkgConfig::LIBDRM PkgConfig::PIXMAN PkgConfig::VULKAN m)
    set_target_properties(mica-capture-damage-test PROPERTIES C_STANDARD 17 C_STANDARD_REQUIRED ON C_EXTENSIONS OFF)
    add_test(NAME compositor.capture-damage COMMAND mica-capture-damage-test)

    # Linux /proc enumeration and SIGTERM/SIGKILL child cleanup, no GPU.
    add_executable(mica-supervisor-children-test
        tests/supervisor_children_test.c src/supervisor_children.c)
    target_include_directories(mica-supervisor-children-test PRIVATE src)
    target_compile_definitions(mica-supervisor-children-test PRIVATE _GNU_SOURCE)
    target_compile_options(mica-supervisor-children-test PRIVATE -Wall -Wextra -Werror)
    set_target_properties(mica-supervisor-children-test PROPERTIES C_STANDARD 17 C_STANDARD_REQUIRED ON)
    add_test(NAME compositor.supervisor-children COMMAND mica-supervisor-children-test)

    # Xwayland's own xdg-output: the global filter, the outputs in pixels and
    # their updates, with headless wlroots outputs and two clients, no GPU.
    set(xdg_output_client ${MICA_GENERATED_DIR}/xdg-output-unstable-v1-client-protocol.h)
    add_custom_command(
        OUTPUT ${xdg_output_client}
        COMMAND ${WAYLAND_SCANNER} client-header
            ${WAYLAND_PROTOCOLS_DIR}/unstable/xdg-output/xdg-output-unstable-v1.xml ${xdg_output_client}
        DEPENDS ${WAYLAND_PROTOCOLS_DIR}/unstable/xdg-output/xdg-output-unstable-v1.xml
        COMMENT "Generating xdg-output-unstable-v1-client-protocol.h")
    add_executable(mica-x11-root-test tests/x11_root_test.c src/x11_root.c ${MICA_OWN_PROTOCOL_SOURCES}
        ${MICA_PROTOCOL_HEADERS} ${xdg_output_client})
    target_include_directories(mica-x11-root-test PRIVATE src ${MICA_GENERATED_DIR})
    target_compile_definitions(mica-x11-root-test PRIVATE WLR_USE_UNSTABLE _POSIX_C_SOURCE=200809L)
    target_compile_options(mica-x11-root-test PRIVATE -Wall -Wextra -Wno-unused-parameter
        -Wno-missing-field-initializers)
    target_link_libraries(mica-x11-root-test PRIVATE mica-pure PkgConfig::WLROOTS PkgConfig::WAYLAND_SERVER
        PkgConfig::WAYLAND_CLIENT PkgConfig::PIXMAN)
    set_target_properties(mica-x11-root-test PROPERTIES C_STANDARD 17 C_STANDARD_REQUIRED ON C_EXTENSIONS OFF)
    add_test(NAME compositor.x11-root COMMAND mica-x11-root-test)

    # Which mica-update-daemon the compositor starts, if any.
    add_executable(mica-updates-start-test tests/updates_start_test.c src/updates.c)
    target_include_directories(mica-updates-start-test PRIVATE src ${MICA_GENERATED_DIR})
    target_compile_definitions(mica-updates-start-test PRIVATE WLR_USE_UNSTABLE _POSIX_C_SOURCE=200809L)
    target_compile_options(mica-updates-start-test PRIVATE -Wall -Wextra -Wno-unused-parameter)
    target_link_libraries(mica-updates-start-test PRIVATE PkgConfig::WLROOTS PkgConfig::WAYLAND_SERVER
        PkgConfig::PIXMAN)
    set_target_properties(mica-updates-start-test PROPERTIES C_STANDARD 17 C_STANDARD_REQUIRED ON C_EXTENSIONS OFF)
    add_test(NAME compositor.updates-start COMMAND mica-updates-start-test)

    find_package(GTest)
    if(GTest_FOUND)
        add_executable(mica-compositor-tests
            tests/backlight_choice_test.cpp
            tests/brightness_model_test.cpp
            tests/frame_clock_test.cpp
            tests/motion_test.cpp
            tests/geometry_test.cpp
            tests/color_sun_test.cpp
            tests/settings_test.cpp
            tests/output_config_test.cpp
            tests/output_key_test.cpp
            tests/path_security_test.cpp
            tests/diagnostics_test.cpp
            tests/sync_test.cpp
            tests/buffer_test.cpp
            tests/x11_space_test.cpp)
        target_compile_options(mica-compositor-tests PRIVATE -Wall -Wextra)
        target_link_libraries(mica-compositor-tests PRIVATE mica-pure GTest::gtest_main)
        include(GoogleTest)
        gtest_discover_tests(mica-compositor-tests TEST_PREFIX "compositor.")
    else()
        message(STATUS "GoogleTest not found: no compositor tests (package gtest)")
    endif()
endif()
