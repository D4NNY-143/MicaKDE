# SPDX-FileCopyrightText: 2026 Brando Giuffrida
# SPDX-License-Identifier: GPL-3.0-or-later

# mica-bluetooth, the session daemon that talks to BlueZ
# (docs/bluetooth.md §6). C17 with sd-bus and sd-event from libsystemd: no
# Qt, no GLib.
find_package(PkgConfig)
if(PkgConfig_FOUND)
    pkg_check_modules(BLUETOOTH_SYSTEMD IMPORTED_TARGET libsystemd)
endif()
if(NOT BLUETOOTH_SYSTEMD_FOUND)
    message(STATUS "libsystemd not found: no mica-bluetooth")
    return()
endif()

add_library(mica-bluetooth-core STATIC
    src/agent.c
    src/bluez.c
    src/describe.c
    src/model.c
    src/operations.c
    src/outcome.c
    src/power.c
    src/question.c
    src/rfkill.c
    src/search.c
    src/service.c
    src/session.c)
target_include_directories(mica-bluetooth-core PUBLIC ${CMAKE_CURRENT_SOURCE_DIR}/src)
target_compile_definitions(mica-bluetooth-core PUBLIC _GNU_SOURCE)
target_compile_options(mica-bluetooth-core PRIVATE -Wall -Wextra -Wno-unused-parameter)
set_target_properties(mica-bluetooth-core PROPERTIES C_STANDARD 17 C_STANDARD_REQUIRED ON C_EXTENSIONS OFF)
# mica.conf (the adapter the user chose) is read and written as the
# compositor does. Who may call (§7.3): common/caller.
target_link_libraries(mica-bluetooth-core PUBLIC mica-pure mica-caller PkgConfig::BLUETOOTH_SYSTEMD)

# Mica's UI (§7.3): where mica-shell and mica-settings are installed, and
# where they are built, trusted only by a daemon run from its build
# directory.
add_executable(mica-bluetooth src/main.c)
target_compile_options(mica-bluetooth PRIVATE -Wall -Wextra -Wno-unused-parameter)
set_target_properties(mica-bluetooth PROPERTIES C_STANDARD 17 C_STANDARD_REQUIRED ON C_EXTENSIONS OFF)
target_link_libraries(mica-bluetooth PRIVATE mica-bluetooth-core)
target_compile_definitions(mica-bluetooth PRIVATE
    MICA_BT_SHELL="${CMAKE_INSTALL_FULL_BINDIR}/mica-shell"
    MICA_BT_SETTINGS="${CMAKE_INSTALL_FULL_BINDIR}/mica-settings")
if(MICA_BUILD_TREE_PATHS)
    target_compile_definitions(mica-bluetooth PRIVATE
        MICA_BT_BUILD_SELF="${CMAKE_CURRENT_BINARY_DIR}/mica-bluetooth"
        MICA_BT_BUILD_SHELL="${CMAKE_BINARY_DIR}/shell/mica-shell"
        MICA_BT_BUILD_SETTINGS="${CMAKE_BINARY_DIR}/settings/mica-settings")
endif()
install(TARGETS mica-bluetooth RUNTIME DESTINATION ${CMAKE_INSTALL_LIBEXECDIR})

if(MICA_BUILD_TOOLS)
    # The daemon the tests run (§11): it trusts the tests' UI clients (the
    # daemon's tests, the client library's and the shell's) and takes a fake /dev/rfkill
    # and /sys. Never installed.
    add_executable(mica-bluetooth-testing src/main.c)
    target_compile_options(mica-bluetooth-testing PRIVATE -Wall -Wextra -Wno-unused-parameter)
    set_target_properties(mica-bluetooth-testing PROPERTIES C_STANDARD 17 C_STANDARD_REQUIRED ON C_EXTENSIONS OFF)
    target_link_libraries(mica-bluetooth-testing PRIVATE mica-bluetooth-core)
    target_compile_definitions(mica-bluetooth-testing PRIVATE MICA_BLUETOOTH_TESTING
        MICA_BT_TEST_UI="${PROJECT_BINARY_DIR}/tests/bluetooth/mica-bluetooth-daemon-test"
        MICA_BT_TEST_CLIENT="${PROJECT_BINARY_DIR}/tests/bluetooth/mica-bluetooth-client-test"
        MICA_BT_TEST_SHELL="${PROJECT_BINARY_DIR}/tests/bluetooth/mica-bluetooth-shell-test")

    # The pure parts: errors, steps, rfkill, names, answers (callers:
    # common/caller).
    find_package(GTest)
    if(GTest_FOUND)
        add_executable(mica-bluetooth-tests
            tests/describe_test.cpp
            tests/outcome_test.cpp
            tests/question_test.cpp
            tests/rfkill_test.cpp)
        target_compile_options(mica-bluetooth-tests PRIVATE -Wall -Wextra)
        target_link_libraries(mica-bluetooth-tests PRIVATE mica-bluetooth-core GTest::gtest_main)
        include(GoogleTest)
        gtest_discover_tests(mica-bluetooth-tests TEST_PREFIX "bluetooth.")
    else()
        message(STATUS "GoogleTest not found: no Bluetooth unit tests (package gtest)")
    endif()
endif()
