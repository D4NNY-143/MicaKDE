# SPDX-FileCopyrightText: 2026 Brando Giuffrida
# SPDX-License-Identifier: GPL-3.0-or-later

# Mica's polkit agent (docs/polkit-agent.md): mica-polkit-agent (GLib and
# libpolkit-agent-1, always running, no interface) and mica-polkit-prompt
# (Qt Quick, one per request). They sit in the same directory in the build
# too: the agent looks for the prompt next to itself.

find_package(PkgConfig REQUIRED)
pkg_check_modules(POLKIT_AGENT_DEPS REQUIRED IMPORTED_TARGET polkit-agent-1 gio-unix-2.0)

# The core, without GLib: the agent and the tests use it.
add_library(mica-polkit-core STATIC agent/agent.cpp agent/agent.hpp protocol.hpp)
target_compile_options(mica-polkit-core PRIVATE -Wall -Wextra)

add_executable(mica-polkit-agent
    agent/main.cpp
    agent/backend.cpp
    agent/backend.hpp
    agent/system.cpp
    agent/system.hpp)
target_compile_options(mica-polkit-agent PRIVATE -Wall -Wextra -Wno-missing-field-initializers)
target_compile_definitions(mica-polkit-agent PRIVATE MICA_LIBEXECDIR="${CMAKE_INSTALL_FULL_LIBEXECDIR}")
target_link_libraries(mica-polkit-agent PRIVATE mica-alloc mica-polkit-core PkgConfig::POLKIT_AGENT_DEPS)
install(TARGETS mica-polkit-agent RUNTIME DESTINATION ${CMAKE_INSTALL_LIBEXECDIR})

if(MICA_BUILD_SHELL)
    add_subdirectory(prompt)
endif()

# The core's tests (GoogleTest, like the compositor's): queue, cancellations,
# identities, protocol. No polkit, no PAM.
if(MICA_BUILD_TOOLS)
    find_package(GTest)
    if(GTest_FOUND)
        include(GoogleTest)
        add_executable(mica-polkit-tests tests/agent_test.cpp)
        target_compile_options(mica-polkit-tests PRIVATE -Wall -Wextra)
        target_link_libraries(mica-polkit-tests PRIVATE mica-polkit-core GTest::gtest_main)
        gtest_discover_tests(mica-polkit-tests TEST_PREFIX "polkit.")
        # Replaces operator new and delete to search freed blocks for the
        # password: its own executable.
        add_executable(mica-polkit-secret-tests tests/secret_test.cpp)
        target_compile_options(mica-polkit-secret-tests PRIVATE -Wall -Wextra)
        target_link_libraries(mica-polkit-secret-tests PRIVATE mica-polkit-core GTest::gtest_main)
        gtest_discover_tests(mica-polkit-secret-tests TEST_PREFIX "polkit.")
    else()
        message(STATUS "GoogleTest not found: no polkit agent tests (package gtest)")
    endif()
endif()
