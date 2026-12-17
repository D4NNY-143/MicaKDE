# SPDX-FileCopyrightText: 2026 Brando Giuffrida
# SPDX-License-Identifier: GPL-3.0-or-later

# mica-brightness, the helper that drives one output's brightness
# (docs/brightness.md §5). C17 on the C library alone: its own DDC/CI over
# /dev/i2c-N, no libddcutil.
add_library(mica-brightness-core STATIC
    src/backlight.c
    src/ddc.c
    src/device.c
    src/fake.c
    src/helper.c
    src/i2c.c
    src/lines.c
    src/probe.c
    src/scheduler.c
    src/transfer.c)
target_include_directories(mica-brightness-core PUBLIC ${CMAKE_CURRENT_SOURCE_DIR}/src)
target_compile_definitions(mica-brightness-core PUBLIC _GNU_SOURCE)
target_compile_options(mica-brightness-core PRIVATE -Wall -Wextra -Wno-unused-parameter)
set_target_properties(mica-brightness-core PROPERTIES C_STANDARD 17 C_STANDARD_REQUIRED ON C_EXTENSIONS OFF)
target_link_libraries(mica-brightness-core PUBLIC mica-alloc)
# The built-in backlight is written through logind (§5.3), with sd-bus.
find_package(PkgConfig)
if(PkgConfig_FOUND)
    pkg_check_modules(SYSTEMD IMPORTED_TARGET libsystemd)
endif()
if(SYSTEMD_FOUND)
    target_compile_definitions(mica-brightness-core PRIVATE MICA_HAVE_SD_BUS)
    target_link_libraries(mica-brightness-core PUBLIC PkgConfig::SYSTEMD)
else()
    message(STATUS "libsystemd not found: mica-brightness can't change a laptop's backlight")
endif()

add_executable(mica-brightness src/main.c)
target_compile_options(mica-brightness PRIVATE -Wall -Wextra -Wno-unused-parameter)
set_target_properties(mica-brightness PROPERTIES C_STANDARD 17 C_STANDARD_REQUIRED ON C_EXTENSIONS OFF)
target_link_libraries(mica-brightness PRIVATE mica-brightness-core)
# Fake monitors and the fake sysfs tree (§12) only where the tests run: the
# packages build without the tools, and their helper ignores both variables.
if(MICA_BUILD_TOOLS)
    target_compile_definitions(mica-brightness PRIVATE MICA_BRIGHTNESS_TESTING)
endif()
install(TARGETS mica-brightness RUNTIME DESTINATION ${CMAKE_INSTALL_LIBEXECDIR})
# The session's user reaches the displays' I2C buses, and i2c-dev is loaded
# at boot (§13). Under the prefix's lib/, not libdir: udev and systemd look
# in /usr/lib on every distribution.
install(FILES 70-mica-i2c.rules DESTINATION lib/udev/rules.d)
install(FILES mica-i2c.conf DESTINATION lib/modules-load.d)

# Protocol, scheduler, fake monitors and the helper's lines, on a fake clock:
# no hardware, no waiting (§12).
if(MICA_BUILD_TOOLS)
    find_package(GTest)
    if(GTest_FOUND)
        add_executable(mica-brightness-tests
            tests/backlight_test.cpp
            tests/ddc_test.cpp
            tests/fake_test.cpp
            tests/helper_test.cpp
            tests/i2c_test.cpp
            tests/lines_test.cpp
            tests/scheduler_test.cpp)
        target_compile_options(mica-brightness-tests PRIVATE -Wall -Wextra)
        target_include_directories(mica-brightness-tests PRIVATE ${PROJECT_SOURCE_DIR}/common/tests)
        target_compile_definitions(mica-brightness-tests PRIVATE
            MICA_TEST_PRIVATE_DIR="${CMAKE_CURRENT_BINARY_DIR}/test-fixtures")
        target_link_libraries(mica-brightness-tests PRIVATE mica-brightness-core GTest::gtest_main)
        include(GoogleTest)
        gtest_discover_tests(mica-brightness-tests TEST_PREFIX "brightness.")
    else()
        message(STATUS "GoogleTest not found: no brightness tests (package gtest)")
    endif()
    # --probe on the fake monitors, as a bug report would run it.
    add_test(NAME brightness.probe-fake COMMAND mica-brightness --probe)
    set_tests_properties(brightness.probe-fake PROPERTIES
        ENVIRONMENT "MICA_BRIGHTNESS_FAKE=${CMAKE_CURRENT_SOURCE_DIR}/tests/monitors.conf"
        PASS_REGULAR_EXPRESSION "HDMI-A-1: fake monitor.*result: ok 100/100.*DP-3: fake monitor.*result: ok 100/100.*OFF-1: fake monitor.*result: no-answer.*NOBUS-1: no bus"
        TIMEOUT 30)
endif()
