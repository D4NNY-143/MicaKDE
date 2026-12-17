# SPDX-FileCopyrightText: 2026 Brando Giuffrida
# SPDX-License-Identifier: GPL-3.0-or-later

# mica-bluetooth against a fake BlueZ on private buses (docs/bluetooth.md
# §11). The fake is Qt: it's test code. The executable's path is the UI
# the test build of the daemon trusts (bluetooth/CMakeLists.txt).
find_package(Qt6 6.5 REQUIRED COMPONENTS DBus Test)
qt_add_executable(mica-bluetooth-daemon-test daemon.cpp children.h fakebluez.h trust.h)
set_target_properties(mica-bluetooth-daemon-test PROPERTIES AUTOMOC ON)
target_include_directories(mica-bluetooth-daemon-test PRIVATE ${PROJECT_SOURCE_DIR}/common/tests)
target_compile_options(mica-bluetooth-daemon-test PRIVATE -Wall -Wextra)
target_compile_definitions(mica-bluetooth-daemon-test PRIVATE
    MICA_BLUETOOTH_DAEMON="$<TARGET_FILE:mica-bluetooth-testing>")
target_link_libraries(mica-bluetooth-daemon-test PRIVATE Qt6::DBus Qt6::Test)
add_dependencies(mica-bluetooth-daemon-test mica-bluetooth-testing)
# sd-event sources that fail (compositor/tests/sd_event_fail_preload.c).
if(TARGET mica-sd-event-fail-preload)
    target_compile_definitions(mica-bluetooth-daemon-test PRIVATE
        MICA_SD_EVENT_FAIL_PRELOAD="${MICA_TEST_PRELOAD_PREFIX}$<TARGET_FILE:mica-sd-event-fail-preload>")
    add_dependencies(mica-bluetooth-daemon-test mica-sd-event-fail-preload)
endif()
add_test(NAME bluetooth-daemon COMMAND mica-bluetooth-daemon-test)
set_tests_properties(bluetooth-daemon PROPERTIES TIMEOUT 180)

# Mica.Bluetooth's model (common/bluetooth) against the same daemon and fake;
# also a UI the test build trusts.
qt_add_executable(mica-bluetooth-client-test client.cpp children.h fakebluez.h harness.h trust.h)
set_target_properties(mica-bluetooth-client-test PROPERTIES AUTOMOC ON)
target_include_directories(mica-bluetooth-client-test PRIVATE ${PROJECT_SOURCE_DIR}/common/tests)
target_compile_options(mica-bluetooth-client-test PRIVATE -Wall -Wextra)
target_compile_definitions(mica-bluetooth-client-test PRIVATE
    MICA_BLUETOOTH_DAEMON="$<TARGET_FILE:mica-bluetooth-testing>")
target_link_libraries(mica-bluetooth-client-test PRIVATE mica-bluetooth-client Qt6::DBus Qt6::Test)
add_dependencies(mica-bluetooth-client-test mica-bluetooth-testing)
add_test(NAME bluetooth-client COMMAND mica-bluetooth-client-test)
set_tests_properties(bluetooth-client PROPERTIES TIMEOUT 120)

# The shell's side (§9.2, §9.3): the questions it draws as the dialog or a
# notification, and airplane mode; also a UI the test build trusts.
find_package(Qt6 6.5 REQUIRED COMPONENTS Quick)
qt_add_executable(mica-bluetooth-shell-test shell.cpp children.h fakebluez.h harness.h trust.h
    ${PROJECT_SOURCE_DIR}/shell/src/bluetoothprompts.cpp
    ${PROJECT_SOURCE_DIR}/shell/src/bluetoothprompts.h
    ${PROJECT_SOURCE_DIR}/shell/src/notifications.cpp
    ${PROJECT_SOURCE_DIR}/shell/src/notifications.h
    ${PROJECT_SOURCE_DIR}/shell/src/systemstatus.cpp
    ${PROJECT_SOURCE_DIR}/shell/src/systemstatus.h)
set_target_properties(mica-bluetooth-shell-test PROPERTIES AUTOMOC ON)
target_include_directories(mica-bluetooth-shell-test PRIVATE ${PROJECT_SOURCE_DIR}/shell/src
    ${PROJECT_SOURCE_DIR}/common/src ${PROJECT_SOURCE_DIR}/common/tests)
target_compile_options(mica-bluetooth-shell-test PRIVATE -Wall -Wextra)
target_compile_definitions(mica-bluetooth-shell-test PRIVATE
    MICA_BLUETOOTH_DAEMON="$<TARGET_FILE:mica-bluetooth-testing>")
target_link_libraries(mica-bluetooth-shell-test PRIVATE mica-bluetooth-client Qt6::DBus Qt6::Quick Qt6::Test)
add_dependencies(mica-bluetooth-shell-test mica-bluetooth-testing)
add_test(NAME bluetooth-shell COMMAND mica-bluetooth-shell-test)
set_tests_properties(bluetooth-shell PROPERTIES TIMEOUT 120)
