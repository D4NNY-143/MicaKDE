# SPDX-FileCopyrightText: 2026 Brando Giuffrida
# SPDX-License-Identifier: GPL-3.0-or-later

# What every Mica app (shell, Settings, Files, lock screen) gets just by
# linking mica-app: the mouse's side buttons as the Back and Forward commands
# (navigationbuttons.cpp). An object library, so its startup function is
# always linked in. GuiPrivate for one QPA call (the same as the keyboard's
# Back key takes): after a Qt update the apps must be rebuilt.
set(QT_NO_PRIVATE_MODULE_WARNING ON)
find_package(Qt6 6.5 REQUIRED COMPONENTS Gui GuiPrivate)

add_library(mica-app OBJECT navigationbuttons.cpp)
target_compile_options(mica-app PRIVATE -Wall -Wextra)
target_link_libraries(mica-app PUBLIC Qt6::Gui PRIVATE Qt6::GuiPrivate)

# Mica.Controls (docs/polkit-agent.md §8): theme, controls and blur shared by
# Mica's Qt Quick interfaces (the shell, Settings, Files, the polkit dialog).
#
# From C++: link mica-controls and mica-controlsplugin,
# Q_IMPORT_QML_PLUGIN(Mica_ControlsPlugin) and, before loading QML,
# mica::controls::install(engine, mode).
find_package(Qt6 6.5 REQUIRED COMPONENTS DBus Gui GuiPrivate Qml Quick QuickControls2 Svg)
find_package(PkgConfig REQUIRED)
pkg_check_modules(CONTROLS_WAYLAND_CLIENT REQUIRED IMPORTED_TARGET wayland-client)
pkg_get_variable(CONTROLS_WAYLAND_PROTOCOLS_DIR wayland-protocols pkgdatadir)
find_program(WAYLAND_SCANNER NAMES wayland-scanner REQUIRED)

qt_standard_project_setup(REQUIRES 6.5)

set(SHELL_SRC ${PROJECT_SOURCE_DIR}/shell/src)

# The blur (ext-background-effect-v1), as in the shell.
set(CONTROLS_GENERATED_DIR ${CMAKE_CURRENT_BINARY_DIR}/protocols)
file(MAKE_DIRECTORY ${CONTROLS_GENERATED_DIR})
set(xml ${CONTROLS_WAYLAND_PROTOCOLS_DIR}/staging/ext-background-effect/ext-background-effect-v1.xml)
add_custom_command(
    OUTPUT ${CONTROLS_GENERATED_DIR}/ext-background-effect-v1-client-protocol.h
           ${CONTROLS_GENERATED_DIR}/ext-background-effect-v1-protocol.c
    COMMAND ${WAYLAND_SCANNER} client-header ${xml} ${CONTROLS_GENERATED_DIR}/ext-background-effect-v1-client-protocol.h
    COMMAND ${WAYLAND_SCANNER} private-code ${xml} ${CONTROLS_GENERATED_DIR}/ext-background-effect-v1-protocol.c
    DEPENDS ${xml}
    COMMENT "Generating the ext-background-effect-v1 client")

qt_add_library(mica-controls STATIC)

set(CONTROLS_QML_FILES
    controls/Theme.qml
    controls/Fill.qml
    controls/Eased.qml
    controls/ColorFade.qml
    controls/Icon.qml
    controls/Chevron.qml
    controls/FocusRing.qml
    controls/Button.qml
    controls/Switch.qml
    controls/Slider.qml
    controls/TextBox.qml
    controls/ListItem.qml
    controls/Shadow.qml
    controls/PanelMotion.qml
    controls/Dialog.qml)
foreach(file IN LISTS CONTROLS_QML_FILES)
    get_filename_component(name ${file} NAME)
    set_source_files_properties(${file} PROPERTIES QT_RESOURCE_ALIAS ${name})
endforeach()
set_source_files_properties(controls/Theme.qml PROPERTIES QT_QML_SINGLETON_TYPE TRUE)

qt_add_qml_module(mica-controls
    URI Mica.Controls
    VERSION 1.0
    OUTPUT_DIRECTORY ${CMAKE_CURRENT_BINARY_DIR}/Mica/Controls
    QML_FILES ${CONTROLS_QML_FILES}
    SOURCES
        src/controls.h
        src/controls.cpp
        ${SHELL_SRC}/appearance.cpp
        ${SHELL_SRC}/appearance.h
        ${SHELL_SRC}/backgroundeffects.cpp
        ${SHELL_SRC}/backgroundeffects.h
        ${SHELL_SRC}/iconprovider.h
        ${SHELL_SRC}/mica.h
        ${CONTROLS_GENERATED_DIR}/ext-background-effect-v1-client-protocol.h
        ${CONTROLS_GENERATED_DIR}/ext-background-effect-v1-protocol.c)

target_include_directories(mica-controls PUBLIC src ${SHELL_SRC} PRIVATE ${CONTROLS_GENERATED_DIR})
target_compile_options(mica-controls PRIVATE -Wall -Wextra)
target_link_libraries(mica-controls PUBLIC
    Qt6::DBus
    Qt6::Gui
    Qt6::Qml
    Qt6::Quick
    Qt6::QuickControls2
    Qt6::Svg
    PRIVATE
    Qt6::GuiPrivate # the windows' wl_surface (backgroundeffects.cpp)
    PkgConfig::CONTROLS_WAYLAND_CLIENT)

# The shared pieces under Qt Quick Test (tests/tst_*.qml): their states,
# fades, keyboard and accessibility, with animation effects on and off.
if(MICA_BUILD_TOOLS)
    find_package(Qt6 6.5 REQUIRED COMPONENTS QuickTest)
    qt_add_executable(mica-controls-test tests/controls_test.cpp)
    target_compile_definitions(mica-controls-test PRIVATE QUICK_TEST_SOURCE_DIR="${CMAKE_CURRENT_SOURCE_DIR}/tests")
    target_compile_options(mica-controls-test PRIVATE -Wall -Wextra)
    target_include_directories(mica-controls-test PRIVATE ${PROJECT_SOURCE_DIR}/common/tests)
    target_link_libraries(mica-controls-test PRIVATE mica-controls mica-controlsplugin Qt6::QuickTest)
    add_test(NAME controls COMMAND mica-controls-test)
    add_test(NAME controls-no-effects COMMAND mica-controls-test)
    set_tests_properties(controls-no-effects PROPERTIES ENVIRONMENT "MICA_TEST_ANIMATION_EFFECTS=no")
    set_tests_properties(controls controls-no-effects PROPERTIES TIMEOUT 120)
endif()

# mica-audio: the audio backend of the shell and Settings (docs/audio.md).
add_subdirectory(audio)
# mica-bluetooth-client: Bluetooth for the shell and Settings
# (docs/bluetooth.md §8).
add_subdirectory(bluetooth)
