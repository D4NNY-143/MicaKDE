# SPDX-FileCopyrightText: 2026 Brando Giuffrida
# SPDX-License-Identifier: GPL-3.0-or-later

# Build the test programs without first building the desktop. The full
# Arch build verifies this partition against CTest and the linked ELF
# files in scripts/ci-lanes.py. Helpers are dependencies of their tests.
function(mica_memcheck_targets)
    foreach(lane native qt notifications)
        add_custom_target(mica-memcheck-${lane})
    endforeach()
    # Sanitizers also exercise programs behind launchers. The applications
    # stay in this build, so that all their sources compile instrumented.
    add_custom_target(mica-cpu-tests)
    add_dependencies(mica-cpu-tests mica-memcheck-native mica-memcheck-qt mica-memcheck-notifications)
    foreach(helper IN ITEMS ${mica_qml_apps} mica-report-gui mica-credential-pending-fixture
            mica-display-test-server mica-bench-cpuload mica-bench-input-fixture mica-bench-probe mica-slowgpu)
        if(TARGET ${helper})
            add_dependencies(mica-cpu-tests ${helper})
        endif()
    endforeach()
    set(programs "")
    set(directories "${PROJECT_SOURCE_DIR}")
    while(directories)
        list(POP_FRONT directories source)
        get_property(children DIRECTORY "${source}" PROPERTY SUBDIRECTORIES)
        list(APPEND directories ${children})
        file(RELATIVE_PATH dir "${PROJECT_SOURCE_DIR}" "${source}")
        if(CMAKE_VERSION VERSION_GREATER_EQUAL 3.28 AND CMAKE_C_FLAGS MATCHES "-fsanitize=[^ ]*address")
            # Start long cases early, particularly the late-registered D-Bus tests.
            get_property(tests DIRECTORY "${source}" PROPERTY TESTS)
            foreach(test IN LISTS tests)
                if(test MATCHES "^(bluetooth-daemon|controls|shell-controls|settings-controls|audio-view)$")
                    set_tests_properties(${test} DIRECTORY "${source}" PROPERTIES COST 3)
                elseif(test MATCHES "^(shell-battery-notices|fuzz-replay[.]notifications|audio-config|updates-daemon)$")
                    set_tests_properties(${test} DIRECTORY "${source}" PROPERTIES COST 2)
                endif()
            endforeach()
        endif()
        get_property(targets DIRECTORY "${source}" PROPERTY BUILDSYSTEM_TARGETS)
        foreach(target IN LISTS targets)
            get_target_property(kind ${target} TYPE)
            if(NOT kind STREQUAL "EXECUTABLE")
                continue()
            elseif(dir STREQUAL "tests/audio")
                add_dependencies(mica-cpu-tests ${target})
                continue()
            elseif(NOT target MATCHES "(-tests?$|^mica-fuzz-replay-|^mica-brightness$)")
                continue()
            endif()
            if(target MATCHES "^mica-(cursor-allocator|text-rendering)-test$")
                continue() # GPU and RHI
            # Keep the other cores busy during the long notification replay.
            elseif(target MATCHES "^mica-(fuzz-replay-(notifications|themefile)|(controls|customshortcuts|taskbar)-test)$")
                set(lane notifications)
            elseif(dir MATCHES "^(common|shell|settings|explorer|tests/bluetooth|tests/updates)$"
                    OR (dir STREQUAL "lock" AND NOT target STREQUAL "mica-lock-security-tests")
                    OR target STREQUAL "mica-fuzz-replay-calculator")
                set(lane qt)
            else()
                set(lane native)
            endif()
            add_dependencies(mica-memcheck-${lane} ${target})
            string(APPEND programs "${lane} $<TARGET_FILE:${target}>\n")
        endforeach()
    endwhile()
    file(GENERATE OUTPUT "${PROJECT_BINARY_DIR}/memcheck-targets-$<CONFIG>.txt" CONTENT "${programs}")
endfunction()

mica_memcheck_targets()
