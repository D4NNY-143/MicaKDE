# SPDX-FileCopyrightText: 2026 Brando Giuffrida
# SPDX-License-Identifier: GPL-3.0-or-later

# mica-lock: the lock screen (ext-session-lock-v1 + PAM).

find_package(Qt6 6.5 REQUIRED COMPONENTS Gui GuiPrivate Svg)
find_package(PkgConfig REQUIRED)
pkg_check_modules(LOCK_DEPS REQUIRED IMPORTED_TARGET wayland-client xkbcommon)
pkg_get_variable(LOCK_WAYLAND_PROTOCOLS_DIR wayland-protocols pkgdatadir)
find_program(WAYLAND_SCANNER NAMES wayland-scanner REQUIRED)
find_library(PAM_LIBRARY pam REQUIRED)

set(LOCK_GENERATED_DIR ${CMAKE_CURRENT_BINARY_DIR}/protocols)
file(MAKE_DIRECTORY ${LOCK_GENERATED_DIR})
set(LOCK_PROTOCOL_SOURCES)
foreach(xml
        staging/ext-session-lock/ext-session-lock-v1.xml
        staging/fractional-scale/fractional-scale-v1.xml
        stable/viewporter/viewporter.xml)
    get_filename_component(name ${xml} NAME_WE)
    set(header ${LOCK_GENERATED_DIR}/${name}-client-protocol.h)
    set(code ${LOCK_GENERATED_DIR}/${name}-protocol.c)
    add_custom_command(
        OUTPUT ${header} ${code}
        COMMAND ${WAYLAND_SCANNER} client-header ${LOCK_WAYLAND_PROTOCOLS_DIR}/${xml} ${header}
        COMMAND ${WAYLAND_SCANNER} private-code ${LOCK_WAYLAND_PROTOCOLS_DIR}/${xml} ${code}
        DEPENDS ${LOCK_WAYLAND_PROTOCOLS_DIR}/${xml}
        COMMENT "Generating the ${name} client")
    list(APPEND LOCK_PROTOCOL_SOURCES ${header} ${code})
endforeach()

qt_add_executable(mica-lock main.cpp coredump.h drawing.h look.h secret.h pam_auth.h shm_pool.h ${LOCK_PROTOCOL_SOURCES})
# The shell's default wallpaper.
qt_add_resources(mica-lock "images"
    PREFIX "/mica"
    BASE ${PROJECT_SOURCE_DIR}
    FILES ${PROJECT_SOURCE_DIR}/images/mica_splash_169.svg)
target_include_directories(mica-lock PRIVATE ${LOCK_GENERATED_DIR} ${PROJECT_SOURCE_DIR}/shell/src)
target_compile_options(mica-lock PRIVATE -Wall -Wextra -Wno-unused-parameter -Wno-missing-field-initializers)
# The theme, the accent and its tonal roles (look.h).
target_link_libraries(mica-lock PRIVATE mica-alloc Qt6::Gui Qt6::Svg PkgConfig::LOCK_DEPS ${PAM_LIBRARY} mica-app
    mica-color mica-theme-tokens)

# Fast, display-independent pixel tests for the actual login blur implementation.
# These run in regular non-GPU CTest jobs and do not require a Wayland session.
if(MICA_BUILD_TOOLS)
    add_executable(mica-lock-blur-tests tests/test_wallpaper_blur.cpp)
    target_link_libraries(mica-lock-blur-tests PRIVATE Qt6::Gui)
    target_compile_options(mica-lock-blur-tests PRIVATE -Wall -Wextra)
    mica_add_qt_test(NAME lock-wallpaper-blur COMMAND mica-lock-blur-tests TIMEOUT 30 LABELS unit)

    # The lock's theme, accent and colors (look.h), on private settings.
    add_executable(mica-lock-look-tests tests/test_lock_look.cpp)
    target_include_directories(mica-lock-look-tests PRIVATE ${PROJECT_SOURCE_DIR}/shell/src)
    target_link_libraries(mica-lock-look-tests PRIVATE Qt6::Gui mica-color mica-theme-tokens)
    target_compile_options(mica-lock-look-tests PRIVATE -Wall -Wextra)
    mica_add_qt_test(NAME lock-look COMMAND mica-lock-look-tests TIMEOUT 30 LABELS unit)

    # The lock's drawing (drawing.h), painted offscreen and read back.
    add_executable(mica-lock-drawing-tests tests/test_lock_drawing.cpp)
    target_include_directories(mica-lock-drawing-tests PRIVATE ${PROJECT_SOURCE_DIR}/shell/src)
    target_link_libraries(mica-lock-drawing-tests PRIVATE Qt6::Gui mica-color mica-theme-tokens)
    target_compile_options(mica-lock-drawing-tests PRIVATE -Wall -Wextra)
    mica_add_qt_test(NAME lock-drawing COMMAND mica-lock-drawing-tests ISOLATE_XDG TIMEOUT 30 LABELS unit)

    # Pure C++20 tests for mica-lock's security-sensitive pieces (no Qt,
    # Wayland server, or system PAM needed).
    add_executable(mica-lock-security-tests tests/test_lock_security.cpp)
    target_link_libraries(mica-lock-security-tests PRIVATE PkgConfig::LOCK_DEPS ${PAM_LIBRARY})
    target_compile_options(mica-lock-security-tests PRIVATE -Wall -Wextra -Werror)
    add_test(NAME lock-security COMMAND mica-lock-security-tests)
    set_tests_properties(lock-security PROPERTIES TIMEOUT 30 LABELS unit)
endif()

install(TARGETS mica-lock RUNTIME DESTINATION ${CMAKE_INSTALL_BINDIR})
# The PAM service: the same check as a console login.
install(FILES mica-lock.pam DESTINATION /etc/pam.d RENAME mica-lock)

# Italian translation: strings in the code are in English, Italian lives
# in i18n/mica-lock_it.ts and ends up in the executable (:/i18n/mica-lock_it.qm, see
# shell/src/language.h). After changing texts:
#   cmake --build build --target update_translations
find_package(Qt6 6.7 REQUIRED COMPONENTS LinguistTools)
qt_add_translations(TARGETS mica-lock SOURCE_TARGETS mica-lock
    TS_FILES i18n/mica-lock_it.ts i18n/mica-lock_pt.ts
    RESOURCE_PREFIX /i18n
    LUPDATE_TARGET mica-lock_lupdate
    LRELEASE_TARGET mica-lock_lrelease
    LUPDATE_OPTIONS -source-language en -target-language it -no-obsolete -locations none)
