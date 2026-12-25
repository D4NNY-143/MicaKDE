# SPDX-FileCopyrightText: 2026 Brando Giuffrida
# SPDX-License-Identifier: GPL-3.0-or-later

# GuiPrivate is needed for a single private API (the taskbar's wl_surface, see
# foreigntoplevels.cpp): after a Qt update the shell must be rebuilt.
set(QT_NO_PRIVATE_MODULE_WARNING ON)
find_package(Qt6 6.5 REQUIRED COMPONENTS DBus Gui GuiPrivate Network Qml Quick QuickControls2 Svg WaylandClient)
find_package(LayerShellQt REQUIRED)

qt_standard_project_setup(REQUIRES 6.5)

# Compile the models and their Qt meta-objects once for the applications and tests.
add_library(mica-apps STATIC
    src/appmodel.cpp src/appmodel.h
    src/appsearch.cpp src/appsearch.h
    src/appusage.cpp src/appusage.h
    src/knownapps.cpp src/knownapps.h)
target_compile_options(mica-apps PRIVATE -Wall -Wextra)
target_link_libraries(mica-apps PUBLIC mica-process)
mica_add_model(mica-notifications notifications Qt6::DBus Qt6::Gui Qt6::Quick)
mica_add_model(mica-system-actions systemactions mica-process Qt6::DBus)
mica_add_model(mica-service-menus servicemenus mica-process)
mica_add_model(mica-network network mica-process Qt6::DBus)

add_library(mica-system-status STATIC src/systemstatus.cpp src/systemstatus.h)
target_include_directories(mica-system-status PUBLIC ${PROJECT_SOURCE_DIR}/common/src)
target_compile_options(mica-system-status PRIVATE -Wall -Wextra)
target_link_libraries(mica-system-status PUBLIC mica-bluetooth-client)
mica_add_model(mica-brightness-model brightness Qt6::Network)
mica_add_model(mica-thumbnails filethumbnails Qt6::Quick)

add_library(mica-battery STATIC
    src/batteryalerts.cpp src/batteryalerts.h
    src/upowerbatteries.cpp src/upowerbatteries.h)
target_compile_options(mica-battery PRIVATE -Wall -Wextra)
target_link_libraries(mica-battery PUBLIC Qt6::DBus)

add_library(mica-shell-config STATIC src/config.cpp src/config.h)
target_compile_options(mica-shell-config PRIVATE -Wall -Wextra)
target_link_libraries(mica-shell-config PUBLIC Qt6::Gui)

mica_add_model(mica-calculator calculator Qt6::Core)
mica_add_model(mica-shell-controller shellcontroller mica-color Qt6::Gui Qt6::DBus Qt6::Network LayerShellQt::Interface)
mica_add_model(mica-transfer-monitor transfermonitor Qt6::DBus)
mica_add_model(mica-launcher-entry launcherentry Qt6::DBus)
mica_add_model(mica-taskbar-model taskbarmodel mica-launcher-entry mica-apps mica-shell-config mica-toplevels Qt6::Network)
mica_add_model(mica-tray tray Qt6::DBus Qt6::Quick)
mica_add_model(mica-sleep-guard sleepguard Qt6::DBus Qt6::Network)
mica_add_model(mica-battery-notices batterynotices mica-notifications mica-battery)
mica_add_model(mica-desktop-model desktopmodel mica-apps mica-system-actions Qt6::Gui Qt6::Network)
mica_add_model(mica-crash-notices crashnotices mica-notifications)
mica_add_model(mica-screen-sharing screensharing Qt6::Gui Qt6::Network)
mica_add_model(mica-accessibility accessibility Qt6::DBus Qt6::Gui Qt6::Network)
mica_add_model(mica-sound-keys soundkeys mica-audio)
mica_add_model(mica-bluetooth-prompts bluetoothprompts mica-notifications mica-bluetooth-client)
target_sources(mica-taskbar-model PRIVATE src/workspaces.cpp src/workspaces.h)

set(mica_shell_models
    mica-shell-controller mica-transfer-monitor mica-launcher-entry mica-taskbar-model
    mica-tray mica-sleep-guard mica-battery-notices
    mica-desktop-model mica-crash-notices mica-screen-sharing mica-accessibility
    mica-sound-keys mica-bluetooth-prompts)

qt_add_executable(mica-shell
    src/main.cpp
    src/audioapps.h
    src/batterysettings.h
    src/desktopexec.h
    src/mimeapps.h
    src/compositorsocket.h
    src/snip.cpp
    src/snip.h
    src/shortcutrunner.cpp
    src/shortcutrunner.h
    src/fileactions.cpp
    src/fileactions.h
    src/fileproperties.cpp
    src/fileproperties.h
    src/jumplists.cpp
    src/jumplists.h
    src/links.h
    src/listdiff.h
    src/mediakeys.cpp
    src/mediakeys.h
    src/asyncprocess.h
    src/micatool.h
    src/wallpaperprovider.h
    src/wallpapercolor.h
    src/screenwindows.cpp
    src/screenwindows.h
    src/windowcapture.cpp
    src/windowcapture.h)

# The default wallpaper, inside the executable:
# ":/mica/images/mica_splash_169.svg".
qt_add_resources(mica-shell "images"
    PREFIX "/mica"
    BASE ${PROJECT_SOURCE_DIR}
    FILES ${PROJECT_SOURCE_DIR}/images/mica_splash_169.svg)

# The taskbar's network and volume icons: Mica's own drawing of the two
# symbols the reference design asks for (a monitor with its Ethernet cable, a
# speaker with its waves), traced to vector so they stay sharp at any size.
qt_add_resources(mica-shell "taskbar-icons"
    PREFIX "/mica"
    BASE ${CMAKE_CURRENT_SOURCE_DIR}
    FILES ${CMAKE_CURRENT_SOURCE_DIR}/assets/network-wired.svg
          ${CMAKE_CURRENT_SOURCE_DIR}/assets/audio-volume.svg
          ${CMAKE_CURRENT_SOURCE_DIR}/assets/audio-output.svg)

# The glyphs of the right-click menus: Microsoft's Segoe Fluent Icons, the
# same font the Settings app draws its item glyphs with. The reference design
# asks for Windows 11's own menu icons ("Ansicht", "Neu", "Anpassen"...),
# which are glyphs of this font; the menus draw them as text (MenuPanel.qml's
# `glyph`).
qt_add_resources(mica-shell "fluent-icons"
    PREFIX "/mica"
    BASE ${PROJECT_SOURCE_DIR}
    FILES ${PROJECT_SOURCE_DIR}/settings/assets/fonts/SegoeFluentIcons.ttf)

# The shell and its fixtures share protocol bindings. Neither fixture
# needs to wait for the full shell to link.
add_library(mica-toplevels STATIC src/foreigntoplevels.cpp src/foreigntoplevels.h)
target_compile_options(mica-toplevels PRIVATE -Wall -Wextra)
target_include_directories(mica-toplevels PUBLIC ${CMAKE_CURRENT_BINARY_DIR})
target_link_libraries(mica-toplevels PUBLIC Qt6::WaylandClient PRIVATE Qt6::GuiPrivate)
if(Qt6_VERSION VERSION_GREATER_EQUAL 6.12)
    set(protocol_visibility PUBLIC_CODE) # Preserve the pre-QTP0006 scanner mode.
endif()
qt_generate_wayland_protocol_client_sources(mica-toplevels ${protocol_visibility}
    FILES ${PROJECT_SOURCE_DIR}/protocols/wlr-foreign-toplevel-management-unstable-v1.xml
          ${PROJECT_SOURCE_DIR}/protocols/mica-toplevel-identifier-v1.xml)

# The clipboard uses ext-data-control directly on Qt's Wayland connection.
find_package(PkgConfig REQUIRED)
pkg_check_modules(SHELL_WAYLAND_PROTOCOLS REQUIRED wayland-protocols>=1.37)
pkg_get_variable(SHELL_WAYLAND_PROTOCOLS_DIR wayland-protocols pkgdatadir)
pkg_check_modules(SHELL_WAYLAND_CLIENT REQUIRED IMPORTED_TARGET wayland-client)
find_program(WAYLAND_SCANNER NAMES wayland-scanner REQUIRED)
mica_add_model(mica-clipboard clipboard Qt6::Quick PRIVATE Qt6::DBus PkgConfig::SHELL_WAYLAND_CLIENT)
set(SHELL_GENERATED_DIR ${CMAKE_CURRENT_BINARY_DIR}/protocols)
file(MAKE_DIRECTORY ${SHELL_GENERATED_DIR})
foreach(name
        ext-data-control/ext-data-control-v1)
    get_filename_component(base ${name} NAME)
    set(xml ${SHELL_WAYLAND_PROTOCOLS_DIR}/staging/${name}.xml)
    set(header ${SHELL_GENERATED_DIR}/${base}-client-protocol.h)
    set(code ${SHELL_GENERATED_DIR}/${base}-protocol.c)
    add_custom_command(
        OUTPUT ${header} ${code}
        COMMAND ${WAYLAND_SCANNER} client-header ${xml} ${header}
        COMMAND ${WAYLAND_SCANNER} private-code ${xml} ${code}
        DEPENDS ${xml}
        COMMENT "Generating the ${base} client")
    target_sources(mica-clipboard PRIVATE ${header} ${code})
endforeach()
target_include_directories(mica-clipboard PRIVATE ${SHELL_GENERATED_DIR})

set(MICA_QML_FILES
    qml/Styles.qml
    qml/Taskbar.qml
    qml/TaskbarButton.qml
    qml/StartGlyph.qml
    qml/StartMenu.qml
    qml/tiles.js
    qml/AppTile.qml
    qml/Switcher.qml
    qml/Wallpaper.qml
    qml/NotificationPopups.qml
    qml/Menus.qml
    qml/ContextMenu.qml
    qml/MenuPanel.qml
    qml/MenuTextField.qml
    qml/MenuTextBox.qml
    qml/TextMenu.qml
    qml/RunDialog.qml
    qml/ConfirmDialog.qml
    qml/BluetoothDialog.qml
    qml/BluetoothDevices.qml
    qml/SourceChooser.qml
    qml/PropertiesDialog.qml
    qml/FileOperations.qml
    qml/CheckBox.qml
    qml/QuickSettings.qml
    qml/NotificationCenter.qml
    qml/TaskView.qml
    qml/DesktopOsd.qml
    qml/VolumeOsd.qml
    qml/SnapLayouts.qml
    qml/SnapAssist.qml
    qml/TaskbarPreview.qml
    qml/TaskbarTooltip.qml
    qml/TrayOverflow.qml
    qml/FileDialogs.qml
    qml/ClipboardPanel.qml
    qml/SnipOverlay.qml
    qml/ShadowRoom.qml)

# The files are in qml/ for tidiness, but in the module they must be at the
# root: so they see each other without imports.
foreach(file IN LISTS MICA_QML_FILES)
    get_filename_component(name ${file} NAME)
    set_source_files_properties(${file} PROPERTIES QT_RESOURCE_ALIAS ${name})
endforeach()
set_source_files_properties(qml/Menus.qml PROPERTIES QT_QML_SINGLETON_TYPE TRUE)
set_source_files_properties(qml/Styles.qml PROPERTIES QT_QML_SINGLETON_TYPE TRUE)

qt_add_qml_module(mica-shell
    URI Mica.Shell
    VERSION 1.0
    # Where Mica.Controls and Mica.Bluetooth.Ui are built, for qmllint.
    IMPORT_PATH ${PROJECT_BINARY_DIR}/common ${PROJECT_BINARY_DIR}/common/bluetooth
    QML_FILES ${MICA_QML_FILES})

target_compile_options(mica-shell PRIVATE -Wall -Wextra)
target_link_libraries(mica-shell PRIVATE
    ${mica_shell_models}
    mica-apps mica-notifications mica-system-actions mica-service-menus
    mica-network mica-system-status mica-brightness-model mica-thumbnails
    mica-battery mica-shell-config mica-calculator mica-toplevels mica-clipboard
    mica-alloc
    mica-settings-catalog # Settings' pages (common/src/settingscatalog.h)
    mica-shortcuts # custom shortcuts' file (common/shortcuts/custom.h)
    Qt6::DBus
    Qt6::Gui
    Qt6::Qml
    Qt6::Quick
    Qt6::Svg
    Qt6::WaylandClient
    PkgConfig::SHELL_WAYLAND_CLIENT
    LayerShellQt::Interface
    mica-controls # Theme, Button, Style, Effects (common/)
    mica-controlsplugin
    mica-capture
    mica-app # the mouse's Back and Forward buttons (common/)
    mica-audio # the sound (common/audio, docs/audio.md)
    mica-bluetooth-client # Bluetooth (common/bluetooth, docs/bluetooth.md)
    mica-bluetooth-uiplugin)

install(TARGETS mica-shell RUNTIME DESTINATION ${CMAKE_INSTALL_BINDIR})

# The tests (ctest): the Exec key of .desktop files, default apps, the
# volume's steps and the animation effects switch Style reads.
if(MICA_BUILD_TOOLS)
    find_package(Qt6 6.5 REQUIRED COMPONENTS Test)
    qt_add_executable(mica-transfer-monitor-test
        tests/transfers.cpp)
    target_include_directories(mica-transfer-monitor-test PRIVATE src)
    target_compile_options(mica-transfer-monitor-test PRIVATE -Wall -Wextra)
    target_link_libraries(mica-transfer-monitor-test PRIVATE mica-transfer-monitor Qt6::Test)
    mica_add_qt_test(NAME shell-transfers COMMAND mica-transfer-monitor-test PRIVATE_DBUS)

    # Run the same ELF/AppImage classification used by desktop and Mica Files.
    qt_add_executable(mica-executable-file-test tests/executablefile.cpp ${PROJECT_SOURCE_DIR}/common/executablefile.h)
    target_compile_options(mica-executable-file-test PRIVATE -Wall -Wextra)
    target_link_libraries(mica-executable-file-test PRIVATE Qt6::Core Qt6::Test)
    mica_add_qt_test(NAME shell-executable-file COMMAND mica-executable-file-test)

    qt_add_executable(mica-desktopexec-test tests/desktopexec.cpp src/desktopexec.h)
    target_include_directories(mica-desktopexec-test PRIVATE src)
    target_compile_options(mica-desktopexec-test PRIVATE -Wall -Wextra)
    target_link_libraries(mica-desktopexec-test PRIVATE Qt6::Core Qt6::Test)
    mica_add_qt_test(NAME shell-exec-desktop COMMAND mica-desktopexec-test)

    qt_add_executable(mica-mimeapps-test tests/mimeapps.cpp src/mimeapps.h)
    target_include_directories(mica-mimeapps-test PRIVATE src)
    target_compile_options(mica-mimeapps-test PRIVATE -Wall -Wextra)
    target_link_libraries(mica-mimeapps-test PRIVATE Qt6::Core Qt6::Test)
    mica_add_qt_test(NAME shell-mimeapps COMMAND mica-mimeapps-test)

    # The shell's own pieces (tests/tst_*.qml) under Qt Quick Test, with fakes
    # of what its windows find in their context (Mica.Bluetooth, Shell,
    # BluetoothPrompts), with animation effects on and off.
    find_package(Qt6 6.5 REQUIRED COMPONENTS QuickTest)
    qt_add_executable(mica-shell-test tests/shell_test.cpp ${PROJECT_SOURCE_DIR}/common/tests/accessibleprobe.h)
    target_compile_definitions(mica-shell-test PRIVATE QUICK_TEST_SOURCE_DIR="${CMAKE_CURRENT_SOURCE_DIR}/tests"
        FAKE_BLUETOOTH="${PROJECT_SOURCE_DIR}/common/bluetooth/tests/FakeBluetooth.qml")
    target_compile_options(mica-shell-test PRIVATE -Wall -Wextra)
    target_include_directories(mica-shell-test PRIVATE ${PROJECT_SOURCE_DIR}/common/tests)
    target_link_libraries(mica-shell-test PRIVATE mica-controls mica-controlsplugin mica-bluetooth-uiplugin Qt6::QuickTest)
    mica_add_qt_test(NAME shell-controls COMMAND mica-shell-test TIMEOUT 60)
    mica_add_qt_test(NAME shell-controls-no-effects COMMAND mica-shell-test TIMEOUT 60
        ENVIRONMENT "MICA_TEST_ANIMATION_EFFECTS=no")

    qt_add_executable(mica-tool-path-test tests/micatool.cpp src/micatool.h)
    target_include_directories(mica-tool-path-test PRIVATE src)
    target_compile_options(mica-tool-path-test PRIVATE -Wall -Wextra)
    target_link_libraries(mica-tool-path-test PRIVATE Qt6::Core Qt6::Test)
    mica_add_qt_test(NAME shell-tool-path COMMAND mica-tool-path-test)

    qt_add_executable(mica-appmodel-watch-test
        tests/appmodel_watch.cpp
        src/desktopexec.h src/mimeapps.h)
    target_include_directories(mica-appmodel-watch-test PRIVATE src)
    target_compile_options(mica-appmodel-watch-test PRIVATE -Wall -Wextra)
    target_link_libraries(mica-appmodel-watch-test PRIVATE mica-apps Qt6::Test)
    mica_add_qt_test(NAME shell-appmodel-watch COMMAND mica-appmodel-watch-test)

    qt_add_executable(mica-private-files-test tests/privatefiles.cpp)
    target_compile_options(mica-private-files-test PRIVATE -Wall -Wextra)
    target_link_libraries(mica-private-files-test PRIVATE Qt6::Core Qt6::Test)
    mica_add_qt_test(NAME shell-private-files COMMAND mica-private-files-test)

    qt_add_executable(mica-snipcrop-test tests/snipcrop.cpp src/snipcrop.h)
    target_include_directories(mica-snipcrop-test PRIVATE src)
    target_compile_options(mica-snipcrop-test PRIVATE -Wall -Wextra)
    target_link_libraries(mica-snipcrop-test PRIVATE Qt6::Gui Qt6::Test)
    mica_add_qt_test(NAME shell-snipcrop COMMAND mica-snipcrop-test)

    qt_add_executable(mica-volumesteps-test tests/volumesteps.cpp ${PROJECT_SOURCE_DIR}/common/audio/volumesteps.h)
    target_include_directories(mica-volumesteps-test PRIVATE ${PROJECT_SOURCE_DIR}/common/audio)
    target_compile_options(mica-volumesteps-test PRIVATE -Wall -Wextra)
    target_link_libraries(mica-volumesteps-test PRIVATE Qt6::Core Qt6::Test)
    mica_add_qt_test(NAME shell-volumesteps COMMAND mica-volumesteps-test)

    qt_add_executable(mica-service-models-test
        tests/service_models.cpp
        src/asyncprocess.h)
    target_include_directories(mica-service-models-test PRIVATE src)
    target_compile_options(mica-service-models-test PRIVATE -Wall -Wextra)
    target_link_libraries(mica-service-models-test PRIVATE mica-network Qt6::Test)
    mica_add_qt_test(NAME shell-service-models COMMAND mica-service-models-test TIMEOUT 90)

    # Switches backed by NetworkManager move at once and come back if the
    # service fails (src/requested.h), against a fake on a private bus.
    qt_add_executable(mica-requested-switches-test
        tests/requested_switches.cpp
        src/requested.h)
    target_include_directories(mica-requested-switches-test PRIVATE src ${PROJECT_SOURCE_DIR}/common/src)
    target_compile_options(mica-requested-switches-test PRIVATE -Wall -Wextra)
    target_link_libraries(mica-requested-switches-test PRIVATE mica-system-status Qt6::Test)
    mica_add_qt_test(NAME shell-requested-switches COMMAND mica-requested-switches-test TIMEOUT 60)

    # The brightness model against a fake compositor socket (docs/brightness.md §9).
    qt_add_executable(mica-brightness-model-test tests/brightness_model.cpp)
    target_include_directories(mica-brightness-model-test PRIVATE src)
    target_compile_options(mica-brightness-model-test PRIVATE -Wall -Wextra)
    target_link_libraries(mica-brightness-model-test PRIVATE mica-brightness-model Qt6::Test)
    mica_add_qt_test(NAME shell-brightness-model COMMAND mica-brightness-model-test TIMEOUT 60)

    qt_add_executable(mica-primary-output-test tests/primaryoutput.cpp ${PROJECT_SOURCE_DIR}/common/primaryoutput.h)
    target_compile_options(mica-primary-output-test PRIVATE -Wall -Wextra)
    target_link_libraries(mica-primary-output-test PRIVATE Qt6::Gui Qt6::Test)
    mica_add_qt_test(NAME shell-primary-output COMMAND mica-primary-output-test)
    qt_add_executable(mica-appearance-effects-test tests/appearance_effects.cpp)
    target_compile_options(mica-appearance-effects-test PRIVATE -Wall -Wextra)
    target_link_libraries(mica-appearance-effects-test PRIVATE mica-controls Qt6::Gui Qt6::Qml Qt6::Quick Qt6::Test)
    mica_add_qt_test(NAME shell-appearance-effects COMMAND mica-appearance-effects-test)
endif()

# Translations: strings in the code are in English; German, French, Spanish
# and Italian live in i18n/mica-shell_{de,fr,es,it}.ts and end up in the
# executable (:/i18n/mica-shell_*.qm, see shell/src/language.h). After
# changing texts:
#   cmake --build build --target update_translations
find_package(Qt6 6.7 REQUIRED COMPONENTS LinguistTools)
qt_add_translations(TARGETS mica-shell SOURCE_TARGETS mica-settings-catalog mica-shell mica-bluetooth-client mica-bluetooth-ui
    mica-apps mica-notifications mica-system-actions mica-service-menus
    mica-network mica-system-status mica-brightness-model mica-thumbnails
    mica-battery mica-shell-config mica-calculator mica-toplevels mica-clipboard
    ${mica_shell_models}
    TS_FILES i18n/mica-shell_de.ts i18n/mica-shell_fr.ts i18n/mica-shell_es.ts i18n/mica-shell_it.ts
    RESOURCE_PREFIX /i18n
    LUPDATE_TARGET mica-shell_lupdate
    LRELEASE_TARGET mica-shell_lrelease
    LUPDATE_OPTIONS -source-language en -no-obsolete -locations none)
