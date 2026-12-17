# SPDX-FileCopyrightText: 2026 Brando Giuffrida
# SPDX-License-Identifier: GPL-3.0-or-later

find_package(Python3 3.13 REQUIRED COMPONENTS Interpreter)
# An RPM archive is an immutable snapshot. When extracted within the CI Git
# checkout, git status would inspect its parent repository and mark the RPM
# dirty because of untracked rpmbuild/ files. Use explicit package provenance.
set(MICA_REPORT_DIRTY "false")
if(DEFINED MICA_PACKAGE_COMMIT AND NOT MICA_PACKAGE_COMMIT STREQUAL "")
    set(MICA_REPORT_COMMIT "${MICA_PACKAGE_COMMIT}")
else()
    execute_process(COMMAND git rev-parse HEAD WORKING_DIRECTORY ${PROJECT_SOURCE_DIR}
        OUTPUT_VARIABLE MICA_REPORT_COMMIT OUTPUT_STRIP_TRAILING_WHITESPACE ERROR_QUIET)
    if(NOT MICA_REPORT_COMMIT)
        set(MICA_REPORT_COMMIT "unknown")
    endif()
    execute_process(COMMAND git status --porcelain --untracked-files=normal
        WORKING_DIRECTORY ${PROJECT_SOURCE_DIR}
        OUTPUT_VARIABLE MICA_REPORT_CHANGES ERROR_QUIET)
    if(MICA_REPORT_CHANGES)
        set(MICA_REPORT_DIRTY "true")
    endif()
endif()
configure_file(mica-report.in mica-report @ONLY)
file(CHMOD ${CMAKE_CURRENT_BINARY_DIR}/mica-report PERMISSIONS
    OWNER_READ OWNER_WRITE OWNER_EXECUTE GROUP_READ GROUP_EXECUTE WORLD_READ WORLD_EXECUTE)
file(GLOB MICA_REPORT_MODULES CONFIGURE_DEPENDS ${CMAKE_CURRENT_SOURCE_DIR}/mica_report/*.py)
set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS ${MICA_REPORT_MODULES})
file(COPY mica_report DESTINATION ${CMAKE_CURRENT_BINARY_DIR}
    PATTERN "__pycache__" EXCLUDE)
install(PROGRAMS ${CMAKE_CURRENT_BINARY_DIR}/mica-report DESTINATION ${CMAKE_INSTALL_BINDIR})
install(DIRECTORY mica_report DESTINATION ${CMAKE_INSTALL_LIBEXECDIR}/report
    PATTERN "__pycache__" EXCLUDE)

option(MICA_REPORT_GUI "Build the standalone report GUI (Qt Widgets)" ${MICA_BUILD_SHELL})
if(MICA_REPORT_GUI)
    find_package(Qt6 6.5 REQUIRED COMPONENTS Widgets)
    add_executable(mica-report-gui gui/main.cpp)
    target_link_libraries(mica-report-gui PRIVATE mica-alloc Qt6::Widgets)
    target_compile_options(mica-report-gui PRIVATE -Wall -Wextra)
    install(TARGETS mica-report-gui RUNTIME DESTINATION ${CMAKE_INSTALL_LIBEXECDIR})
    install(FILES mica-report.desktop DESTINATION ${CMAKE_INSTALL_DATADIR}/applications)
endif()
if(MICA_BUILD_TOOLS)
    add_test(NAME reporting COMMAND ${Python3_EXECUTABLE} -m unittest discover
        -s ${CMAKE_CURRENT_SOURCE_DIR}/tests -v)
    set_tests_properties(reporting PROPERTIES
        ENVIRONMENT "PYTHONPATH=${CMAKE_CURRENT_SOURCE_DIR}"
        TIMEOUT 60)
    if(MICA_REPORT_GUI)
        add_test(NAME reporting-gui COMMAND ${Python3_EXECUTABLE}
            ${CMAKE_CURRENT_SOURCE_DIR}/tests/gui_smoke.py $<TARGET_FILE:mica-report-gui>)
        set_tests_properties(reporting-gui PROPERTIES TIMEOUT 30)
    endif()
endif()
