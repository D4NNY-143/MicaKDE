# SPDX-FileCopyrightText: 2026 Brando Giuffrida
# SPDX-License-Identifier: GPL-3.0-or-later

# mica-terminal-lookup: the terminal of docs/keyboard.md §11 (terminal.h),
# for mica-terminal (Win+Enter), the updater and Settings. C17, common/alloc
# only.
add_library(mica-terminal-lookup STATIC terminal.c)
target_include_directories(mica-terminal-lookup PUBLIC ${CMAKE_CURRENT_SOURCE_DIR})
target_compile_definitions(mica-terminal-lookup PRIVATE _GNU_SOURCE)
target_compile_options(mica-terminal-lookup PRIVATE -Wall -Wextra)
target_link_libraries(mica-terminal-lookup PUBLIC mica-alloc)
set_target_properties(mica-terminal-lookup PROPERTIES C_STANDARD 17 C_STANDARD_REQUIRED ON C_EXTENSIONS OFF
    POSITION_INDEPENDENT_CODE ON)

add_executable(mica-terminal mica-terminal.c)
target_compile_options(mica-terminal PRIVATE -Wall -Wextra)
target_link_libraries(mica-terminal PRIVATE mica-terminal-lookup)
set_target_properties(mica-terminal PROPERTIES C_STANDARD 17 C_STANDARD_REQUIRED ON C_EXTENSIONS OFF)
install(TARGETS mica-terminal RUNTIME DESTINATION ${CMAKE_INSTALL_LIBEXECDIR})

if(MICA_BUILD_TOOLS)
    find_package(GTest)
    if(GTest_FOUND)
        add_executable(mica-terminal-tests tests/terminal_test.cpp)
        add_dependencies(mica-terminal-tests mica-terminal)
        target_include_directories(mica-terminal-tests PRIVATE ${PROJECT_SOURCE_DIR}/common/tests)
        target_compile_definitions(mica-terminal-tests PRIVATE MICA_TEST_PRIVATE_DIR="${CMAKE_CURRENT_BINARY_DIR}/test-fixtures")
        target_compile_options(mica-terminal-tests PRIVATE -Wall -Wextra)
        target_link_libraries(mica-terminal-tests PRIVATE mica-terminal-lookup GTest::gtest_main)
        include(GoogleTest)
        gtest_discover_tests(mica-terminal-tests TEST_PREFIX "terminal."
            PROPERTIES ENVIRONMENT "MICA_TERMINAL_PROGRAM=$<TARGET_FILE:mica-terminal>")
    endif()
endif()
