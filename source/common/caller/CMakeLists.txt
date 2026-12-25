# SPDX-FileCopyrightText: 2026 Brando Giuffrida
# SPDX-License-Identifier: GPL-3.0-or-later

# mica-sandbox: Flatpak and Snap sandbox detection from /proc (sandbox.h),
# shared by the compositor and the session daemons. Pure C17, no dependencies.
add_library(mica-sandbox STATIC sandbox.c)
# Included as "caller/sandbox.h".
target_include_directories(mica-sandbox PUBLIC ${PROJECT_SOURCE_DIR}/common PRIVATE ${CMAKE_CURRENT_SOURCE_DIR})
target_compile_definitions(mica-sandbox PRIVATE _GNU_SOURCE)
target_compile_options(mica-sandbox PRIVATE -Wall -Wextra -Wno-unused-parameter)
set_target_properties(mica-sandbox PROPERTIES C_STANDARD 17 C_STANDARD_REQUIRED ON C_EXTENSIONS OFF)

# mica-caller: who may call a Mica session daemon on D-Bus (caller.h),
# shared by mica-bluetooth and mica-update-daemon. C17 with sd-bus.
find_package(PkgConfig)
if(PkgConfig_FOUND)
    pkg_check_modules(CALLER_SYSTEMD IMPORTED_TARGET libsystemd)
endif()
if(NOT CALLER_SYSTEMD_FOUND)
    return()
endif()

add_library(mica-caller STATIC caller.c)
# Included as "caller/caller.h".
target_include_directories(mica-caller PUBLIC ${PROJECT_SOURCE_DIR}/common PRIVATE ${CMAKE_CURRENT_SOURCE_DIR})
target_compile_definitions(mica-caller PRIVATE _GNU_SOURCE)
target_compile_options(mica-caller PRIVATE -Wall -Wextra -Wno-unused-parameter)
set_target_properties(mica-caller PROPERTIES C_STANDARD 17 C_STANDARD_REQUIRED ON C_EXTENSIONS OFF)
target_link_libraries(mica-caller PUBLIC mica-sandbox PkgConfig::CALLER_SYSTEMD)
# The caller's pidfd from the bus (systemd 256 and later): a PID could be
# reused while it's checked.
include(CheckCSourceCompiles)
set(CMAKE_REQUIRED_INCLUDES ${CALLER_SYSTEMD_INCLUDE_DIRS})
set(CMAKE_REQUIRED_LIBRARIES ${CALLER_SYSTEMD_LINK_LIBRARIES})
check_c_source_compiles("
#include <systemd/sd-bus.h>
int main(void) { int fd; return sd_bus_creds_get_pidfd_dup(0, &fd) + (int)SD_BUS_CREDS_PIDFD; }"
    MICA_HAVE_PIDFD_CREDS)
unset(CMAKE_REQUIRED_INCLUDES)
unset(CMAKE_REQUIRED_LIBRARIES)
if(MICA_HAVE_PIDFD_CREDS)
    target_compile_definitions(mica-caller PRIVATE MICA_HAVE_PIDFD_CREDS)
endif()

if(MICA_BUILD_TOOLS)
    # Sandboxes on a fake /proc, Mica's executables, a pidfd's process.
    find_package(GTest)
    if(GTest_FOUND)
        add_executable(mica-caller-tests tests/caller_test.cpp)
        target_compile_options(mica-caller-tests PRIVATE -Wall -Wextra)
        target_include_directories(mica-caller-tests PRIVATE ${CMAKE_CURRENT_SOURCE_DIR}
            ${PROJECT_SOURCE_DIR}/common/tests)
        target_compile_definitions(mica-caller-tests PRIVATE
            MICA_TEST_PRIVATE_DIR="${CMAKE_CURRENT_BINARY_DIR}/test-fixtures")
        target_link_libraries(mica-caller-tests PRIVATE mica-caller GTest::gtest_main)
        if(MICA_HAVE_PIDFD_CREDS)
            target_compile_definitions(mica-caller-tests PRIVATE MICA_HAVE_PIDFD_CREDS)
        endif()
        include(GoogleTest)
        gtest_discover_tests(mica-caller-tests TEST_PREFIX "caller.")
    endif()
endif()
