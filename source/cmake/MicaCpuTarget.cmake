# Mica targets modern x86-64 hardware (roughly 2017 and newer). The supported
# binary baseline is x86-64-v3, independently of the Vulkan 1.4 GPU requirement.
# An explicit local override is useful for repeatable CPU benchmarks or for
# optimizing a locally built installation (for example -march=znver5).
# Below-v3 overrides are unsupported except for controlled A/B measurements.
set(MICA_CPU_TARGET "x86-64-v3" CACHE STRING
    "x86-64 -march target (minimum supported: x86-64-v3; local: native, znver5)")
set_property(CACHE MICA_CPU_TARGET PROPERTY STRINGS x86-64-v3 x86-64-v4 native znver5)
if(CMAKE_SYSTEM_PROCESSOR MATCHES "^(x86_64|amd64|AMD64)$")
    if(MICA_CPU_TARGET STREQUAL "")
        message(FATAL_ERROR "MICA_CPU_TARGET must not be empty on x86-64")
    endif()
    include(CheckCCompilerFlag)
    include(CheckCXXCompilerFlag)
    string(MAKE_C_IDENTIFIER "${MICA_CPU_TARGET}" MICA_CPU_TARGET_IDENTIFIER)
    set(MICA_C_MARCH_TEST "MICA_C_MARCH_${MICA_CPU_TARGET_IDENTIFIER}")
    set(MICA_CXX_MARCH_TEST "MICA_CXX_MARCH_${MICA_CPU_TARGET_IDENTIFIER}")
    check_c_compiler_flag("-march=${MICA_CPU_TARGET}" ${MICA_C_MARCH_TEST})
    check_cxx_compiler_flag("-march=${MICA_CPU_TARGET}" ${MICA_CXX_MARCH_TEST})
    # Check the result *variables*; expanding their values can leave an invalid
    # if(NOT OR NOT) when one or both compiler flag probes fail.
    if(NOT ${MICA_C_MARCH_TEST} OR NOT ${MICA_CXX_MARCH_TEST})
        message(FATAL_ERROR
            "Compiler does not support MICA_CPU_TARGET='${MICA_CPU_TARGET}' for both C and C++")
    endif()
    # Applied after CMake's inherited CFLAGS/CXXFLAGS so the intended target
    # is effective even on distributions whose defaults contain -march=x86-64.
    # Only Mica's compiled code is affected, not Qt, wlroots, Mesa or shaders.
    add_compile_options("-march=${MICA_CPU_TARGET}")
    message(STATUS "Mica x86-64 code-generation target: ${MICA_CPU_TARGET}")
else()
    message(STATUS "MICA_CPU_TARGET is x86-64-only; no CPU ISA flag on this target")
endif()
