# SPDX-FileCopyrightText: 2026 Brando Giuffrida
# SPDX-License-Identifier: GPL-3.0-or-later

# Mica's Settings app: Rust and GPUI (source/settings), installed as
# mica-settings. The GPUI/Arke crates it needs are vendored under arke/.

find_program(CARGO_EXECUTABLE NAMES cargo)
if(NOT CARGO_EXECUTABLE)
    message(FATAL_ERROR "mica-settings needs Cargo (Rust 1.100 or newer)")
endif()

if(CMAKE_BUILD_TYPE STREQUAL "Debug")
    set(MICA_SETTINGS_CARGO_PROFILE_ARGS)
    set(MICA_SETTINGS_CARGO_PROFILE_DIR debug)
else()
    set(MICA_SETTINGS_CARGO_PROFILE_ARGS --release)
    set(MICA_SETTINGS_CARGO_PROFILE_DIR release)
endif()

set(MICA_SETTINGS_CARGO_TARGET_DIR ${CMAKE_BINARY_DIR}/cargo-settings)
set(MICA_SETTINGS_CARGO_BINARY
    ${MICA_SETTINGS_CARGO_TARGET_DIR}/${MICA_SETTINGS_CARGO_PROFILE_DIR}/mica-settings-gpui)
# The shell and the tests look for the built app beside the other apps
# (build/settings/mica-settings).
set(MICA_SETTINGS_BINARY ${CMAKE_CURRENT_BINARY_DIR}/mica-settings)

add_custom_target(mica-settings ALL
    COMMAND ${CMAKE_COMMAND} -E env
        "CARGO_TARGET_DIR=${MICA_SETTINGS_CARGO_TARGET_DIR}"
        ${CARGO_EXECUTABLE} build --locked ${MICA_SETTINGS_CARGO_PROFILE_ARGS}
    COMMAND ${CMAKE_COMMAND} -E copy ${MICA_SETTINGS_CARGO_BINARY} ${MICA_SETTINGS_BINARY}
    WORKING_DIRECTORY ${CMAKE_CURRENT_SOURCE_DIR}
    BYPRODUCTS ${MICA_SETTINGS_CARGO_BINARY}
    VERBATIM
    COMMENT "Building mica-settings (Rust/GPUI)")

install(PROGRAMS ${MICA_SETTINGS_BINARY}
    DESTINATION ${CMAKE_INSTALL_BINDIR} RENAME mica-settings)
install(FILES mica-settings.desktop DESTINATION ${CMAKE_INSTALL_DATADIR}/applications)
