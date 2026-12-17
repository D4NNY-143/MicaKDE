# SPDX-FileCopyrightText: 2026 Brando Giuffrida
# SPDX-License-Identifier: GPL-3.0-or-later

# GuiPrivate is needed for a single private API (the taskbar's wl_surface, see
# foreigntoplevels.cpp): after a Qt update the shell must be rebuilt.
set(QT_NO_PRIVATE_MODULE_WARNING ON)
find_package(Qt6 6.5 REQUIRED COMPONENTS DBus Gui GuiPrivate Qml Quick QuickControls2 Svg WaylandClient)
find_package(LayerShellQt REQUIRED)

qt_standard_project_setup(REQUIRES 6.5)

qt_add_executable(mica-shell
    src/main.cpp
    src/accessibility.cpp
    src/accessibility.h
    src/appmodel.cpp
    src/appmodel.h
    src/audioapps.h
    src/desktopexec.h
    src/mimeapps.h
    src/clipboard.cpp
    src/clipboard.h
    src/snip.cpp
    src/snip.h
    src/soundkeys.cpp
    src/soundkeys.h
    src/config.cpp
    src/config.h
    src/filethumbnails.cpp
    src/filethumbnails.h
    src/fileactions.cpp
    src/fileactions.h
    src/fileproperties.cpp
    src/fileproperties.h
    src/desktopmodel.cpp
    src/desktopmodel.h
    src/foreigntoplevels.cpp
    src/foreigntoplevels.h
    src/iconprovider.h
    src/jumplists.cpp
    src/jumplists.h
    src/links.h
    src/mediakeys.cpp
    src/mediakeys.h
    src/asyncprocess.h
    src/bluetoothprompts.cpp
    src/bluetoothprompts.h
    src/network.cpp
    src/network.h
    src/notifications.cpp
    src/shellcontroller.cpp
    src/shellcontroller.h
    src/servicemenus.cpp
    src/servicemenus.h
    src/systemactions.cpp
    src/systemactions.h
    src/micatool.h
    src/systemstatus.cpp
    src/systemstatus.h
    src/brightness.cpp
    src/brightness.h
    src/transfermonitor.cpp
    src/transfermonitor.h
    src/taskbarmodel.cpp
    src/tray.cpp
    src/taskbarmodel.h
    src/wallpaperprovider.h
    src/screenwindows.cpp
    src/screenwindows.h
    src/windowcapture.cpp
    src/windowcapture.h
    src/workspaces.cpp
    src/workspaces.h)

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

# The list of open windows, published by the compositor.
qt_generate_wayland_protocol_client_sources(mica-shell
    FILES ${PROJECT_SOURCE_DIR}/protocols/wlr-foreign-toplevel-management-unstable-v1.xml)

# Window previews (Alt+Tab): ext-* protocols, used through libwayland directly
# (see windowcapture.cpp).
find_package(PkgConfig REQUIRED)
pkg_check_modules(SHELL_WAYLAND_PROTOCOLS REQUIRED wayland-protocols>=1.37)
pkg_get_variable(SHELL_WAYLAND_PROTOCOLS_DIR wayland-protocols pkgdatadir)
pkg_check_modules(SHELL_WAYLAND_CLIENT REQUIRED IMPORTED_TARGET wayland-client)
find_program(WAYLAND_SCANNER NAMES wayland-scanner REQUIRED)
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
    target_sources(mica-shell PRIVATE ${header} ${code})
endforeach()
target_include_directories(mica-shell PRIVATE ${SHELL_GENERATED_DIR})

set(MICA_QML_FILES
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

qt_add_qml_module(mica-shell
    URI Mica.Shell
    VERSION 1.0
    QML_FILES ${MICA_QML_FILES})

target_compile_options(mica-shell PRIVATE -Wall -Wextra)
target_link_libraries(mica-shell PRIVATE
    Qt6::DBus
    Qt6::Gui
    Qt6::Qml
    Qt6::Quick
    Qt6::Svg
    Qt6::WaylandClient
    PkgConfig::SHELL_WAYLAND_CLIENT
    Qt6::GuiPrivate # the taskbar's wl_surface (see foreigntoplevels.cpp)
    LayerShellQt::Interface
    mica-controls # Theme, Button, Style, Effects (common/)
    mica-controlsplugin
    mica-capture
    mica-app # the mouse's Back and Forward buttons (common/)
    mica-audio # the sound (common/audio, docs/audio.md)
    mica-bluetooth-client # Bluetooth (common/bluetooth, docs/bluetooth.md)
    mica-bluetooth-uiplugin
)

install(TARGETS mica-shell RUNTIME DESTINATION ${CMAKE_INSTALL_BINDIR})

# The tests (ctest): the Exec key of .desktop files, default apps, the
# volume's steps and the animation effects switch Style reads.
if(MICA_BUILD_TOOLS)
    find_package(Qt6 6.5 REQUIRED COMPONENTS Test)
    qt_add_executable(mica-transfer-monitor-test
        tests/transfers.cpp src/transfermonitor.cpp src/transfermonitor.h)
    target_include_directories(mica-transfer-monitor-test PRIVATE src)
    target_compile_options(mica-transfer-monitor-test PRIVATE -Wall -Wextra)
    target_link_libraries(mica-transfer-monitor-test PRIVATE Qt6::Core Qt6::DBus Qt6::Test)
    find_program(DBUS_RUN_SESSION_EXECUTABLE dbus-run-session)
    if(DBUS_RUN_SESSION_EXECUTABLE)
        add_test(NAME shell-transfers
            COMMAND ${DBUS_RUN_SESSION_EXECUTABLE} -- $<TARGET_FILE:mica-transfer-monitor-test>)
    else()
        add_test(NAME shell-transfers COMMAND mica-transfer-monitor-test)
    endif()

    # Run the same ELF/AppImage classification used by desktop and Mica Files.
    qt_add_executable(mica-executable-file-test tests/executablefile.cpp ${PROJECT_SOURCE_DIR}/common/executablefile.h)
    target_compile_options(mica-executable-file-test PRIVATE -Wall -Wextra)
    target_link_libraries(mica-executable-file-test PRIVATE Qt6::Core Qt6::Test)
    add_test(NAME shell-executable-file COMMAND mica-executable-file-test)

    qt_add_executable(mica-desktopexec-test tests/desktopexec.cpp src/desktopexec.h)
    target_include_directories(mica-desktopexec-test PRIVATE src)
    target_compile_options(mica-desktopexec-test PRIVATE -Wall -Wextra)
    target_link_libraries(mica-desktopexec-test PRIVATE Qt6::Core Qt6::Test)
    add_test(NAME shell-exec-desktop COMMAND mica-desktopexec-test)

    qt_add_executable(mica-mimeapps-test tests/mimeapps.cpp src/mimeapps.h)
    target_include_directories(mica-mimeapps-test PRIVATE src)
    target_compile_options(mica-mimeapps-test PRIVATE -Wall -Wextra)
    target_link_libraries(mica-mimeapps-test PRIVATE Qt6::Core Qt6::Test)
    add_test(NAME shell-mimeapps COMMAND mica-mimeapps-test)

    # The shell's own pieces (tests/tst_*.qml) under Qt Quick Test, with fakes
    # of what its windows find in their context (Mica.Bluetooth, Shell,
    # BluetoothPrompts), with animation effects on and off.
    find_package(Qt6 6.5 REQUIRED COMPONENTS QuickTest)
    qt_add_executable(mica-shell-test tests/shell_test.cpp)
    target_compile_definitions(mica-shell-test PRIVATE QUICK_TEST_SOURCE_DIR="${CMAKE_CURRENT_SOURCE_DIR}/tests"
        FAKE_BLUETOOTH="${PROJECT_SOURCE_DIR}/common/bluetooth/tests/FakeBluetooth.qml")
    target_compile_options(mica-shell-test PRIVATE -Wall -Wextra)
    target_include_directories(mica-shell-test PRIVATE ${PROJECT_SOURCE_DIR}/common/tests)
    target_link_libraries(mica-shell-test PRIVATE mica-controls mica-controlsplugin mica-bluetooth-uiplugin Qt6::QuickTest)
    add_test(NAME shell-controls COMMAND mica-shell-test)
    add_test(NAME shell-controls-no-effects COMMAND mica-shell-test)
    set_tests_properties(shell-controls-no-effects PROPERTIES ENVIRONMENT "MICA_TEST_ANIMATION_EFFECTS=no")
    set_tests_properties(shell-controls shell-controls-no-effects PROPERTIES TIMEOUT 60)

    qt_add_executable(mica-tool-path-test tests/micatool.cpp src/micatool.h)
    target_include_directories(mica-tool-path-test PRIVATE src)
    target_compile_options(mica-tool-path-test PRIVATE -Wall -Wextra)
    target_link_libraries(mica-tool-path-test PRIVATE Qt6::Core Qt6::Test)
    add_test(NAME shell-tool-path COMMAND mica-tool-path-test)

    qt_add_executable(mica-appmodel-watch-test
        tests/appmodel_watch.cpp src/appmodel.cpp src/appmodel.h src/desktopexec.h src/mimeapps.h)
    target_include_directories(mica-appmodel-watch-test PRIVATE src)
    target_compile_options(mica-appmodel-watch-test PRIVATE -Wall -Wextra)
    target_link_libraries(mica-appmodel-watch-test PRIVATE Qt6::Core Qt6::Test)
    add_test(NAME shell-appmodel-watch COMMAND mica-appmodel-watch-test)

    qt_add_executable(mica-private-files-test tests/privatefiles.cpp)
    target_compile_options(mica-private-files-test PRIVATE -Wall -Wextra)
    target_link_libraries(mica-private-files-test PRIVATE Qt6::Core Qt6::Test)
    add_test(NAME shell-private-files COMMAND mica-private-files-test)

    qt_add_executable(mica-snipcrop-test tests/snipcrop.cpp src/snipcrop.h)
    target_include_directories(mica-snipcrop-test PRIVATE src)
    target_compile_options(mica-snipcrop-test PRIVATE -Wall -Wextra)
    target_link_libraries(mica-snipcrop-test PRIVATE Qt6::Gui Qt6::Test)
    add_test(NAME shell-snipcrop COMMAND mica-snipcrop-test)

    qt_add_executable(mica-volumesteps-test tests/volumesteps.cpp ${PROJECT_SOURCE_DIR}/common/audio/volumesteps.h)
    target_include_directories(mica-volumesteps-test PRIVATE ${PROJECT_SOURCE_DIR}/common/audio)
    target_compile_options(mica-volumesteps-test PRIVATE -Wall -Wextra)
    target_link_libraries(mica-volumesteps-test PRIVATE Qt6::Core Qt6::Test)
    add_test(NAME shell-volumesteps COMMAND mica-volumesteps-test)

    qt_add_executable(mica-service-models-test
        tests/service_models.cpp
        src/asyncprocess.h src/network.cpp src/network.h)
    target_include_directories(mica-service-models-test PRIVATE src)
    target_compile_options(mica-service-models-test PRIVATE -Wall -Wextra)
    target_link_libraries(mica-service-models-test PRIVATE Qt6::Core Qt6::DBus Qt6::Test)
    add_test(NAME shell-service-models COMMAND mica-service-models-test)
    set_tests_properties(shell-service-models PROPERTIES TIMEOUT 90)

    # Switches backed by NetworkManager move at once and come back if the
    # service fails (src/requested.h), against a fake on a private bus.
    qt_add_executable(mica-requested-switches-test
        tests/requested_switches.cpp
        src/requested.h src/systemstatus.cpp src/systemstatus.h)
    target_include_directories(mica-requested-switches-test PRIVATE src)
    target_compile_options(mica-requested-switches-test PRIVATE -Wall -Wextra)
    target_link_libraries(mica-requested-switches-test PRIVATE mica-bluetooth-client Qt6::Core Qt6::DBus Qt6::Test)
    add_test(NAME shell-requested-switches COMMAND mica-requested-switches-test)
    set_tests_properties(shell-requested-switches PROPERTIES TIMEOUT 60)

    # The brightness model against a fake compositor socket (docs/brightness.md §9).
    find_package(Qt6 6.5 REQUIRED COMPONENTS Network)
    qt_add_executable(mica-brightness-model-test tests/brightness_model.cpp src/brightness.cpp src/brightness.h)
    target_include_directories(mica-brightness-model-test PRIVATE src)
    target_compile_options(mica-brightness-model-test PRIVATE -Wall -Wextra)
    target_link_libraries(mica-brightness-model-test PRIVATE Qt6::Core Qt6::Network Qt6::Test)
    add_test(NAME shell-brightness-model COMMAND mica-brightness-model-test)
    set_tests_properties(shell-brightness-model PROPERTIES TIMEOUT 60)

    qt_add_executable(mica-primary-output-test tests/primaryoutput.cpp ${PROJECT_SOURCE_DIR}/common/primaryoutput.h)
    target_compile_options(mica-primary-output-test PRIVATE -Wall -Wextra)
    target_link_libraries(mica-primary-output-test PRIVATE Qt6::Gui Qt6::Test)
    add_test(NAME shell-primary-output COMMAND mica-primary-output-test)
    qt_add_executable(mica-appearance-effects-test tests/appearance_effects.cpp)
    target_compile_options(mica-appearance-effects-test PRIVATE -Wall -Wextra)
    target_link_libraries(mica-appearance-effects-test PRIVATE mica-controls Qt6::Gui Qt6::Test)
    add_test(NAME shell-appearance-effects COMMAND mica-appearance-effects-test)
endif()

# Translations: strings in the code are in English; German, French, Spanish
# and Italian live in i18n/mica-shell_{de,fr,es,it}.ts and end up in the
# executable (:/i18n/mica-shell_*.qm, see shell/src/language.h). After
# changing texts:
#   cmake --build build --target update_translations
find_package(Qt6 6.7 REQUIRED COMPONENTS LinguistTools)
qt_add_translations(TARGETS mica-shell SOURCE_TARGETS mica-shell mica-bluetooth-client mica-bluetooth-ui
    TS_FILES i18n/mica-shell_de.ts i18n/mica-shell_fr.ts i18n/mica-shell_es.ts i18n/mica-shell_it.ts
    RESOURCE_PREFIX /i18n
    LUPDATE_TARGET mica-shell_lupdate
    LRELEASE_TARGET mica-shell_lrelease
    LUPDATE_OPTIONS -source-language en -no-obsolete -locations none)
