# SPDX-FileCopyrightText: 2026 Brando Giuffrida
# SPDX-License-Identifier: GPL-3.0-or-later

cmake_minimum_required(VERSION 3.22)

project(mica
    VERSION 0.2.0
    DESCRIPTION "A modern, fluid and sharp desktop environment for Linux"
    LANGUAGES C CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)
set(CMAKE_EXPORT_COMPILE_COMMANDS ON)

# CPU code generation and compiler feature probes (also tested standalone).
include(cmake/MicaCpuTarget.cmake)

if(NOT CMAKE_BUILD_TYPE AND NOT CMAKE_CONFIGURATION_TYPES)
    set(CMAKE_BUILD_TYPE RelWithDebInfo CACHE STRING "Build type" FORCE)
endif()

include(GNUInstallDirs)

# Resolve dynamic symbols before starting an executable and make the complete
# relocation table read-only. Distribution toolchains often add these flags,
# but release artifacts built directly with CMake need the same protection.
include(CheckLinkerFlag)
check_linker_flag(C "LINKER:-z,relro,-z,now" MICA_LINKER_FULL_RELRO)
if(MICA_LINKER_FULL_RELRO)
    add_link_options("LINKER:-z,relro,-z,now")
endif()

option(MICA_BUILD_CAPTURE_TOOLS "Build the lightweight screen-dump CLI separately from the GPU test tools" OFF)
option(MICA_BUILD_GPU_TEST_TOOLS "Build GPU-intensive test clients (only relevant when MICA_BUILD_TOOLS=ON)" ON)

option(MICA_BUILD_COMPOSITOR "Build the compositor (needs wlroots)" ON)
option(MICA_BUILD_FUZZERS "Build libFuzzer fuzz targets (needs Clang)" OFF)
option(MICA_BUILD_SHELL "Build the shell, Files and Settings (needs Qt 6 and LayerShellQt)" ON)
option(MICA_BUILD_TOOLS "Build the test tools (mica-screen-dump, mica-windows, mica-input...) and the tests (ctest)" ON)
if(MICA_BUILD_FUZZERS AND NOT MICA_BUILD_COMPOSITOR)
    message(FATAL_ERROR "MICA_BUILD_FUZZERS requires MICA_BUILD_COMPOSITOR. For a standalone build, use sh fuzz/build.sh.")
endif()
if(MICA_BUILD_TOOLS)
    enable_testing()
    find_package(Python3 3.13 REQUIRED COMPONENTS Interpreter)
    add_test(NAME packaging-update COMMAND ${Python3_EXECUTABLE} -m unittest discover
        -s ${PROJECT_SOURCE_DIR}/packaging/tests -v)
    set_tests_properties(packaging-update PROPERTIES TIMEOUT 120 LABELS distro-packaging)
    add_test(NAME script-tests COMMAND ${Python3_EXECUTABLE} -m unittest discover
        -s ${PROJECT_SOURCE_DIR}/scripts/tests -v)
    # The script suite runs Git and release-signing subprocesses under parallel CI load.
    set_tests_properties(script-tests PROPERTIES TIMEOUT 120)
    add_test(NAME documentation COMMAND ${Python3_EXECUTABLE} ${PROJECT_SOURCE_DIR}/scripts/check-docs.py)
    add_test(NAME shared-values COMMAND ${Python3_EXECUTABLE} ${PROJECT_SOURCE_DIR}/scripts/check-shared-values.py)
    # Direct libc allocations outside common/alloc (docs/memory-allocation-policy.md, "Enforcement").
    add_test(NAME allocation-sites COMMAND ${Python3_EXECUTABLE} ${PROJECT_SOURCE_DIR}/scripts/check-allocations.py)
    # The context menu entries' keys: the menus' and Settings' (docs/renderer.md §14.12).
    add_test(NAME context-menu-keys COMMAND ${Python3_EXECUTABLE} ${PROJECT_SOURCE_DIR}/scripts/check-menu-keys.py)
    # Reports only until the private controls are replaced (docs/visual-coherence.md §8).
    add_test(NAME qml-motion COMMAND ${Python3_EXECUTABLE} ${PROJECT_SOURCE_DIR}/scripts/check-qml-motion.py)
    add_test(NAME functional-harness COMMAND ${Python3_EXECUTABLE} -m unittest discover
        -s ${PROJECT_SOURCE_DIR}/tests/harness -v)
    set_tests_properties(documentation shared-values allocation-sites context-menu-keys qml-motion
        functional-harness PROPERTIES TIMEOUT 30)
    set_tests_properties(functional-harness PROPERTIES
        ENVIRONMENT "PYTHONPATH=${PROJECT_SOURCE_DIR}/tests/functional")
endif()

option(MICA_BUILD_REPORT "Build the standalone diagnostic reporter (needs Python 3.13+)" ON)
if(MICA_BUILD_REPORT)
    add_subdirectory(report)
endif()

# The allocation helpers, in every build: the C code allocates through them,
# and every C++ program installs their new handler (alloc/new_handler.h).
add_subdirectory(common/alloc)
# The shortcut table and matcher (needs xkbcommon), for the compositor, the
# shell and Settings only: a reporter-only build must not need xkbcommon.
if(MICA_BUILD_COMPOSITOR OR MICA_BUILD_SHELL)
    add_subdirectory(common/shortcuts)
    # The terminal lookup and mica-terminal (Win+Enter, the updater, Settings).
    add_subdirectory(common/terminal)
endif()
if(MICA_BUILD_COMPOSITOR)
    add_subdirectory(compositor)
    add_subdirectory(brightness)
    add_subdirectory(common/caller)
    add_subdirectory(bluetooth)
    add_subdirectory(session)
    # Parsers of untrusted bytes: replayed in ctest, fuzzed with libFuzzer
    # when MICA_BUILD_FUZZERS is on (docs/testing.md, "Fuzzing").
    add_subdirectory(fuzz)
endif()
option(MICA_BUILD_POLKIT "Build the polkit agent (needs polkit-agent-1; the prompt also needs the shell's Qt)" ON)
if(MICA_BUILD_SHELL OR MICA_BUILD_CAPTURE_TOOLS OR MICA_BUILD_TOOLS)
    add_subdirectory(capture)
endif()
if(MICA_BUILD_SHELL)
    add_subdirectory(common)
    add_subdirectory(shell)
    add_subdirectory(settings)
    add_subdirectory(explorer)
    add_subdirectory(lock)
    add_subdirectory(portal)
    add_subdirectory(greeter)
    # Theme and style files and the styles' pictures (docs/configuration.md,
    # "Theme files"): theme= and the *-style= keys of mica.conf pick them.
    install(DIRECTORY themes/ DESTINATION ${CMAKE_INSTALL_DATADIR}/mica/themes FILES_MATCHING PATTERN "*.conf" PATTERN "*.png")
endif()
if(MICA_BUILD_POLKIT)
    add_subdirectory(polkit)
endif()
if(MICA_BUILD_TOOLS OR MICA_BUILD_CAPTURE_TOOLS)
    add_subdirectory(tools)
endif()
if(MICA_BUILD_TOOLS)
    # The functional and sharpness tests, in sessions without a display
    # (tests/functional): they need the compositor and a GPU; without a GPU
    # they are reported as skipped (code 77).
    if(MICA_BUILD_COMPOSITOR)
        if(Python3_FOUND)
            # One entry per module (test_shell.py becomes functional-shell),
            # so each stays well within its timeout however the suite grows.
            file(GLOB MICA_FUNCTIONAL_MODULES CONFIGURE_DEPENDS ${PROJECT_SOURCE_DIR}/tests/functional/test_*.py)
            set(MICA_FUNCTIONAL_TESTS)
            foreach(module_path IN LISTS MICA_FUNCTIONAL_MODULES)
                get_filename_component(module ${module_path} NAME_WE)
                string(REGEX REPLACE "^test_" "" name ${module})
                string(REPLACE "_" "-" name ${name})
                add_test(NAME functional-${name}
                    COMMAND ${Python3_EXECUTABLE} ${PROJECT_SOURCE_DIR}/tests/functional/run.py ${module})
                list(APPEND MICA_FUNCTIONAL_TESTS functional-${name})
            endforeach()
            add_test(NAME sharpness COMMAND ${Python3_EXECUTABLE} ${PROJECT_SOURCE_DIR}/tests/functional/run.py --sharpness)
            add_test(NAME sharpness-cpu COMMAND ${Python3_EXECUTABLE} ${PROJECT_SOURCE_DIR}/tests/functional/run.py --sharpness)
            set_tests_properties(${MICA_FUNCTIONAL_TESTS} sharpness sharpness-cpu PROPERTIES
                ENVIRONMENT "MICA_BUILD=${CMAKE_BINARY_DIR}"
                SKIP_RETURN_CODE 77
                TIMEOUT 600
                LABELS gpu
                RUN_SERIAL TRUE)
            set_property(TEST ${MICA_FUNCTIONAL_TESTS} APPEND PROPERTY LABELS functional)
            set_property(TEST sharpness-cpu APPEND PROPERTY ENVIRONMENT "MICA_SYNC_FILE=0")
        endif()
    endif()
    # A private PipeWire and WirePlumber for the audio tests (docs/audio.md).
    add_subdirectory(tests/audio)
    # A fake BlueZ for mica-bluetooth (docs/bluetooth.md §11).
    if(TARGET mica-bluetooth-testing AND MICA_BUILD_SHELL)
        add_subdirectory(tests/bluetooth)
    endif()

    # Memcheck runs a test tens of times slower: its workflow multiplies every
    # declared TIMEOUT (docs/ci-lanes.md, "Stage 3").
    set(MICA_TEST_TIMEOUT_SCALE 1 CACHE STRING "Multiply every declared test TIMEOUT by this")
    if(NOT MICA_TEST_TIMEOUT_SCALE EQUAL 1)
        if(CMAKE_VERSION VERSION_LESS 3.28)
            message(FATAL_ERROR "MICA_TEST_TIMEOUT_SCALE needs CMake 3.28")
        endif()
        function(mica_scale_test_timeouts directory)
            get_property(tests DIRECTORY ${directory} PROPERTY TESTS)
            foreach(test IN LISTS tests)
                get_test_property(${test} TIMEOUT DIRECTORY ${directory} timeout)
                if(timeout)
                    math(EXPR timeout "${timeout} * ${MICA_TEST_TIMEOUT_SCALE}")
                    set_tests_properties(${test} DIRECTORY ${directory} PROPERTIES TIMEOUT ${timeout})
                endif()
            endforeach()
            get_property(children DIRECTORY ${directory} PROPERTY SUBDIRECTORIES)
            foreach(child IN LISTS children)
                mica_scale_test_timeouts(${child})
            endforeach()
        endfunction()
        mica_scale_test_timeouts(${PROJECT_SOURCE_DIR})
    endif()
endif()

# Experimental Ubuntu 26.10 binary package. Opt-in so other distributions and
# local builds do not accidentally produce Debian packages.
option(MICA_PACKAGE_DEB "Enable experimental Debian package generation" OFF)
if(MICA_PACKAGE_DEB)
    if(NOT CMAKE_SYSTEM_NAME STREQUAL "Linux")
        message(FATAL_ERROR "Mica DEB packaging requires Linux")
    endif()
    set(CPACK_GENERATOR "DEB")
    set(MICA_PACKAGE_CHANNEL "experimental" CACHE STRING "Mica distribution channel (experimental or beta)")
    if(MICA_PACKAGE_CHANNEL STREQUAL "beta")
        set(CPACK_PACKAGE_NAME "mica")
        set(CPACK_PACKAGE_VERSION "${PROJECT_VERSION}")
        set(CPACK_DEBIAN_PACKAGE_CONFLICTS "mica-git")
        set(CPACK_DEBIAN_PACKAGE_REPLACES "mica-git")
    elseif(MICA_PACKAGE_CHANNEL STREQUAL "experimental")
        set(CPACK_PACKAGE_NAME "mica-git")
        set(CPACK_DEBIAN_PACKAGE_CONFLICTS "mica")
        set(CPACK_DEBIAN_PACKAGE_REPLACES "mica")
    else()
        message(FATAL_ERROR "Unknown MICA_PACKAGE_CHANNEL: ${MICA_PACKAGE_CHANNEL}")
    endif()
    # Embed the selected revision in Debian Version for reliable updater comparisons.
    # Unstamped local/CI preview builds retain the ordinary project version.
    set(MICA_PACKAGE_COMMIT "" CACHE STRING "Short Git commit for the DEB version")
    if(MICA_PACKAGE_CHANNEL STREQUAL "experimental" AND NOT MICA_PACKAGE_COMMIT STREQUAL "")
        string(LENGTH "${MICA_PACKAGE_COMMIT}" MICA_PACKAGE_COMMIT_LENGTH)
        if(NOT MICA_PACKAGE_COMMIT MATCHES "^[0-9a-f]+$" OR
           MICA_PACKAGE_COMMIT_LENGTH LESS 7 OR MICA_PACKAGE_COMMIT_LENGTH GREATER 40)
            message(FATAL_ERROR "MICA_PACKAGE_COMMIT must be a hexadecimal Git commit abbreviation")
        endif()
        set(CPACK_PACKAGE_VERSION "${PROJECT_VERSION}+git${MICA_PACKAGE_COMMIT}")
    endif()
    set(CPACK_PACKAGE_VENDOR "Mica Desktop")
    set(CPACK_PACKAGE_CONTACT "Mica contributors <d4nny-143@users.noreply.github.com>")
    set(CPACK_PACKAGE_DESCRIPTION_SUMMARY "${PROJECT_DESCRIPTION}")
    set(CPACK_RESOURCE_FILE_LICENSE "${PROJECT_SOURCE_DIR}/LICENSE")
    set(CPACK_DEBIAN_PACKAGE_MAINTAINER "${CPACK_PACKAGE_CONTACT}")
    set(CPACK_DEBIAN_FILE_NAME DEB-DEFAULT)
    set(CPACK_DEBIAN_PACKAGE_SHLIBDEPS ON)
    # Stripped, as makepkg and rpmbuild do: with debug info the 0.1.0 DEB was
    # 78 MiB. Build IDs stay, so a backtrace can still be matched to the binary.
    set(CPACK_STRIP_FILES ON)
    set(CPACK_DEBIAN_COMPRESSION_TYPE "xz")
    # Executables, icon themes and launch scripts require these at runtime
    # even when not linked as ELF libraries (shlibdeps handles the rest).
    # Mica uses Breeze by default; Qt needs the SVG icon engine to render it.
    # ScreenCast and Screenshot use wlr; this is required even without Recommends.
    set(CPACK_DEBIAN_PACKAGE_DEPENDS
        "git, curl, apt, dpkg, sudo, util-linux, xdg-utils, xdg-terminal-exec, xdg-desktop-portal-wlr, breeze-icon-theme, qt6-svg-plugins, qt6-wayland, layer-shell-qt, xwayland, pipewire, wireplumber, polkitd, dbus-user-session, python3 (>= 3.13), python3-numpy, python3-pil, qml6-module-qtquick, qml6-module-qtquick-controls, qml6-module-qtquick-layouts, qml6-module-qtqml-workerscript")
    # Bluetooth needs only BlueZ (docs/bluetooth.md §10), as Fedora's
    # Recommends and Arch's optional dependency. GTK remains a
    # recommended backend for generic portals; wlr is a hard dependency for
    # screen capture (session/mica-portals.conf).
    set(CPACK_DEBIAN_PACKAGE_RECOMMENDS
        "bluez, konsole | x-terminal-emulator, xdg-desktop-portal, xdg-desktop-portal-gtk")
    # Unlike the native Arch/Fedora specs, CPack installs these explicitly.
    set(CPACK_PACKAGING_INSTALL_PREFIX "/usr")
    include(CPack)
endif()
