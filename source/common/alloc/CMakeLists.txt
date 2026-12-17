# SPDX-FileCopyrightText: 2026 Brando Giuffrida
# SPDX-License-Identifier: GPL-3.0-or-later

# mica-alloc: the host allocation helpers (alloc.h,
# docs/memory-allocation-policy.md), for the compositor, the session
# daemons and libmica-capture. C17, no dependencies.
add_library(mica-alloc STATIC alloc.c)
# Included as "alloc/alloc.h".
target_include_directories(mica-alloc PUBLIC ${PROJECT_SOURCE_DIR}/common)
target_compile_definitions(mica-alloc PRIVATE _GNU_SOURCE)
target_compile_options(mica-alloc PRIVATE -Wall -Wextra)
set_target_properties(mica-alloc PROPERTIES C_STANDARD 17 C_STANDARD_REQUIRED ON C_EXTENSIONS OFF
    POSITION_INDEPENDENT_CODE ON)

if(MICA_BUILD_TOOLS)
    # The contract and the failure line. calloc and realloc are wrapped so a
    # real allocation failure can be forced.
    add_executable(mica-alloc-test tests/alloc_test.c)
    target_compile_options(mica-alloc-test PRIVATE -Wall -Wextra -Werror)
    target_link_options(mica-alloc-test PRIVATE -Wl,--wrap=calloc -Wl,--wrap=realloc)
    target_link_libraries(mica-alloc-test PRIVATE mica-alloc)
    set_target_properties(mica-alloc-test PROPERTIES C_STANDARD 17 C_STANDARD_REQUIRED ON)
    # The failure paths run in children that abort: flush their coverage.
    if(CMAKE_C_FLAGS MATCHES "--coverage")
        target_compile_definitions(mica-alloc-test PRIVATE MICA_TEST_COVERAGE)
    endif()
    add_test(NAME alloc.helpers COMMAND mica-alloc-test)

    # The C++ new handler, in a child that aborts.
    add_executable(mica-new-handler-test tests/new_handler_test.cpp)
    target_compile_options(mica-new-handler-test PRIVATE -Wall -Wextra -Werror)
    target_link_libraries(mica-new-handler-test PRIVATE mica-alloc)
    target_include_directories(mica-new-handler-test PRIVATE ${PROJECT_SOURCE_DIR}/common/tests)
    set_target_properties(mica-new-handler-test PROPERTIES CXX_STANDARD 17 CXX_STANDARD_REQUIRED ON)
    if(CMAKE_CXX_FLAGS MATCHES "--coverage")
        target_compile_definitions(mica-new-handler-test PRIVATE MICA_TEST_COVERAGE)
    endif()
    if(CMAKE_CXX_FLAGS MATCHES "-fsanitize=[^ ]*address")
        target_compile_definitions(mica-new-handler-test PRIVATE MICA_TEST_ASAN)
    endif()
    add_test(NAME alloc.new-handler COMMAND mica-new-handler-test)
    set_tests_properties(alloc.new-handler PROPERTIES SKIP_RETURN_CODE 77)
endif()
