# SPDX-FileCopyrightText: 2026 Brando Giuffrida
# SPDX-License-Identifier: GPL-3.0-or-later

# Mica's Settings app: Qt Quick, like the shell, whose pieces it partly reuses
# (installed apps, system programs, system status).
set(QT_NO_PRIVATE_MODULE_WARNING ON)
find_package(Qt6 6.5 REQUIRED COMPONENTS DBus Gui GuiPrivate Network Qml Quick QuickControls2 Svg)

qt_standard_project_setup(REQUIRES 6.5)

# Output configuration is native and built even when test tools are disabled.
find_package(PkgConfig REQUIRED)
pkg_check_modules(DISPLAYS_WAYLAND REQUIRED IMPORTED_TARGET wayland-client)
find_program(DISPLAYS_WAYLAND_SCANNER NAMES wayland-scanner REQUIRED)
set(DISPLAYS_GENERATED_DIR ${CMAKE_CURRENT_BINARY_DIR}/protocols)
file(MAKE_DIRECTORY ${DISPLAYS_GENERATED_DIR})
set(DISPLAYS_PROTOCOL_SOURCES)
foreach(name wlr-output-management-unstable-v1 mica-output-preview-v1)
    set(xml ${PROJECT_SOURCE_DIR}/protocols/${name}.xml)
    set(header ${DISPLAYS_GENERATED_DIR}/${name}-client-protocol.h)
    set(code ${DISPLAYS_GENERATED_DIR}/${name}-protocol.c)
    add_custom_command(OUTPUT ${header} ${code}
        COMMAND ${DISPLAYS_WAYLAND_SCANNER} client-header ${xml} ${header}
        COMMAND ${DISPLAYS_WAYLAND_SCANNER} private-code ${xml} ${code}
        DEPENDS ${xml})
    list(APPEND DISPLAYS_PROTOCOL_SOURCES ${header} ${code})
endforeach()
add_library(mica-displays STATIC src/displays.cpp src/displays.h ${DISPLAYS_PROTOCOL_SOURCES})
target_include_directories(mica-displays PUBLIC src PRIVATE ${DISPLAYS_GENERATED_DIR})
target_link_libraries(mica-displays PUBLIC Qt6::Gui PRIVATE PkgConfig::DISPLAYS_WAYLAND)
target_compile_options(mica-displays PRIVATE -Wall -Wextra)

set(SHELL_SRC ${PROJECT_SOURCE_DIR}/shell/src)

qt_add_executable(mica-settings
    src/main.cpp
    src/about.cpp
    src/about.h
    src/accounts.cpp
    src/accounts.h
    src/antivirus.cpp
    src/antivirus.h
    src/firewall.cpp
    src/firewall.h
    src/adguard.cpp
    src/adguard.h
    src/gaming.cpp
    src/gaming.h
    src/ethernet.cpp
    src/ethernet.h
    src/datetime.cpp
    src/datetime.h
    src/defaultapps.cpp
    src/defaultapps.h
    src/keyboardlayouts.cpp
    src/keyboardlayouts.h
    src/preferences.cpp
    src/preferences.h
    src/packagemanager.cpp
    src/packagemanager.h
    src/updates.cpp
    src/updates.h
    ${PROJECT_SOURCE_DIR}/compositor/src/color.c # night light's temperature, read as the compositor does
    ${PROJECT_SOURCE_DIR}/compositor/src/color.h
    ${PROJECT_SOURCE_DIR}/compositor/src/legacy_names.c
    ${PROJECT_SOURCE_DIR}/compositor/src/legacy_names.h
    ${SHELL_SRC}/appmodel.cpp
    ${SHELL_SRC}/appmodel.h
    ${SHELL_SRC}/audioapps.h
    ${SHELL_SRC}/iconprovider.h
    ${SHELL_SRC}/mica.h
    ${SHELL_SRC}/network.cpp
    ${SHELL_SRC}/network.h
    ${SHELL_SRC}/systemactions.cpp
    ${SHELL_SRC}/systemactions.h
    ${SHELL_SRC}/systemstatus.cpp
    ${SHELL_SRC}/systemstatus.h
    ${SHELL_SRC}/brightness.cpp
    ${SHELL_SRC}/brightness.h)
target_include_directories(mica-settings PRIVATE ${SHELL_SRC} ${PROJECT_SOURCE_DIR}/compositor/src)

set(SETTINGS_QML_FILES
    qml/Main.qml
    qml/Card.qml
    qml/BrightnessCard.qml
    qml/CardGroup.qml
    qml/LinkCard.qml
    qml/Choice.qml
    qml/RadioButton.qml
    qml/LevelBar.qml
    qml/MoreMenu.qml
    qml/BluetoothDevice.qml
    qml/AddDeviceDialog.qml
    qml/StillVisibleCard.qml
    qml/PageHeader.qml
    qml/SecurityTile.qml
    qml/Page.qml
    qml/pages/HomePage.qml
    qml/pages/SystemPage.qml
    qml/pages/DisplayPage.qml
    qml/pages/SoundPage.qml
    qml/pages/SoundDevicePage.qml
    qml/pages/VolumeMixerPage.qml
    qml/pages/NotificationsPage.qml
    qml/pages/PowerPage.qml
    qml/pages/AboutPage.qml
    qml/pages/UpdatesPage.qml
    qml/pages/BluetoothPage.qml
    qml/pages/NetworkPage.qml
    qml/pages/PersonalizationPage.qml
    qml/pages/BackgroundPage.qml
    qml/pages/ColorsPage.qml
    qml/pages/TaskbarPage.qml
    qml/pages/AppsPage.qml
    qml/pages/InstalledAppsPage.qml
    qml/pages/DefaultAppsPage.qml
    qml/pages/DefaultAppPage.qml
    qml/pages/TimeLanguagePage.qml
    qml/pages/DateTimePage.qml
    qml/pages/KeyboardPage.qml
    qml/pages/NightLightPage.qml
    qml/pages/AccessibilityPage.qml
    qml/pages/MousePage.qml
    qml/pages/TouchpadPage.qml
    qml/pages/ClipboardPage.qml
    qml/pages/AccountsPage.qml
    qml/pages/GamingPage.qml
    qml/pages/PrivacyPage.qml
    qml/pages/VirusPage.qml
    qml/pages/FirewallPage.qml
    qml/pages/AdGuardPage.qml
    qml/pages/EthernetPage.qml
    qml/pages/FocusPage.qml
    qml/pages/StoragePage.qml
    qml/pages/NearbySharingPage.qml)

foreach(file IN LISTS SETTINGS_QML_FILES)
    get_filename_component(name ${file} NAME)
    set_source_files_properties(${file} PROPERTIES QT_RESOURCE_ALIAS ${name})
endforeach()

qt_add_qml_module(mica-settings
    URI Mica.Settings
    VERSION 1.0
    QML_FILES ${SETTINGS_QML_FILES})

target_compile_options(mica-settings PRIVATE -Wall -Wextra)
target_compile_definitions(mica-settings PRIVATE MICA_VERSION="${PROJECT_VERSION}")

# The shell's default wallpaper, to show it and compute its Mica color.
qt_add_resources(mica-settings "images"
    PREFIX "/mica"
    BASE ${PROJECT_SOURCE_DIR}
    FILES ${PROJECT_SOURCE_DIR}/images/mica_splash_169.svg)

# Windows 11's own Settings artwork, the original files: the navigation icons
# (whose PNGs come from Microsoft's app, as the reference asks), the account
# picture, the Focus item's icon and Segoe Fluent Icons for the items' glyphs.
qt_add_resources(mica-settings "settings-artwork"
    PREFIX "/mica"
    BASE ${CMAKE_CURRENT_SOURCE_DIR}
    FILES ${CMAKE_CURRENT_SOURCE_DIR}/assets/nav/system.png
          ${CMAKE_CURRENT_SOURCE_DIR}/assets/nav/bluetooth.png
          ${CMAKE_CURRENT_SOURCE_DIR}/assets/nav/network.png
          ${CMAKE_CURRENT_SOURCE_DIR}/assets/nav/personalization.png
          ${CMAKE_CURRENT_SOURCE_DIR}/assets/nav/apps.png
          ${CMAKE_CURRENT_SOURCE_DIR}/assets/nav/accounts.png
          ${CMAKE_CURRENT_SOURCE_DIR}/assets/nav/time-language.png
          ${CMAKE_CURRENT_SOURCE_DIR}/assets/nav/gaming.png
          ${CMAKE_CURRENT_SOURCE_DIR}/assets/nav/accessibility.png
          ${CMAKE_CURRENT_SOURCE_DIR}/assets/nav/privacy.png
          ${CMAKE_CURRENT_SOURCE_DIR}/assets/nav/updates.png
          ${CMAKE_CURRENT_SOURCE_DIR}/assets/account.png
          ${CMAKE_CURRENT_SOURCE_DIR}/assets/focus.svg
          ${CMAKE_CURRENT_SOURCE_DIR}/assets/fonts/SegoeFluentIcons.ttf)
target_link_libraries(mica-settings PRIVATE
    mica-displays
    Qt6::DBus
    Qt6::Gui
    Qt6::Network
    Qt6::Qml
    Qt6::Quick
    Qt6::QuickControls2
    Qt6::Svg
    mica-controls # Theme, Button, TextBox, Style (common/)
    mica-controlsplugin
    mica-app # the mouse's Back and Forward buttons (common/)
    mica-audio # the sound (common/audio, docs/audio.md)
    mica-bluetooth-client # Bluetooth (common/bluetooth, docs/bluetooth.md)
    mica-bluetooth-uiplugin) # pacman-Update (src/pacmanupdates.cpp)

install(TARGETS mica-settings RUNTIME DESTINATION ${CMAKE_INSTALL_BINDIR})
install(FILES mica-settings.desktop DESTINATION ${CMAKE_INSTALL_DATADIR}/applications)

# Translations: strings in the code are in English; German, French, Spanish
# and Italian live in i18n/mica-settings_{de,fr,es,it}.ts and end up in the
# executable (:/i18n/mica-settings_*.qm, see shell/src/language.h). After
# changing texts:
#   cmake --build build --target update_translations
find_package(Qt6 6.7 REQUIRED COMPONENTS LinguistTools)
qt_add_translations(TARGETS mica-settings SOURCE_TARGETS mica-settings mica-displays mica-controls mica-bluetooth-client mica-bluetooth-ui
    TS_FILES i18n/mica-settings_de.ts i18n/mica-settings_fr.ts i18n/mica-settings_es.ts i18n/mica-settings_it.ts
    RESOURCE_PREFIX /i18n
    LUPDATE_TARGET mica-settings_lupdate
    LRELEASE_TARGET mica-settings_lrelease
    LUPDATE_OPTIONS -source-language en -no-obsolete -locations none)

# Settings' own pieces (tests/tst_*.qml) under Qt Quick Test, with fake
# Mica.Bluetooth and Mica.Updates, with animation effects on and off.
if(MICA_BUILD_TOOLS)
    find_package(Qt6 6.5 REQUIRED COMPONENTS QuickTest)
    qt_add_executable(mica-settings-test tests/settings_test.cpp)
    target_compile_definitions(mica-settings-test PRIVATE QUICK_TEST_SOURCE_DIR="${CMAKE_CURRENT_SOURCE_DIR}/tests"
        FAKE_BLUETOOTH="${PROJECT_SOURCE_DIR}/common/bluetooth/tests/FakeBluetooth.qml")
    target_compile_options(mica-settings-test PRIVATE -Wall -Wextra)
    target_include_directories(mica-settings-test PRIVATE ${PROJECT_SOURCE_DIR}/common/tests)
    target_link_libraries(mica-settings-test PRIVATE mica-controls mica-controlsplugin mica-bluetooth-uiplugin Qt6::QuickTest)
    add_test(NAME settings-controls COMMAND mica-settings-test)
    add_test(NAME settings-controls-no-effects COMMAND mica-settings-test)
    set_tests_properties(settings-controls-no-effects PROPERTIES ENVIRONMENT "MICA_TEST_ANIMATION_EFFECTS=no")
    set_tests_properties(settings-controls settings-controls-no-effects PROPERTIES TIMEOUT 60)
endif()

if(MICA_BUILD_TOOLS AND MICA_BUILD_COMPOSITOR)
    find_package(Qt6 6.5 REQUIRED COMPONENTS Test)
    qt_add_executable(mica-displays-test tests/displays_test.cpp)
    target_include_directories(mica-displays-test PRIVATE ${DISPLAYS_GENERATED_DIR})
    target_link_libraries(mica-displays-test PRIVATE mica-displays Qt6::Test PkgConfig::DISPLAYS_WAYLAND)
    target_compile_options(mica-displays-test PRIVATE -Wall -Wextra)
    target_link_options(mica-displays-test PRIVATE
        -Wl,--wrap=wl_display_flush -Wl,--wrap=wl_display_dispatch -Wl,--wrap=wl_display_disconnect)
    add_dependencies(mica-displays-test mica-display-test-server)
    add_test(NAME settings-displays COMMAND mica-displays-test $<TARGET_FILE:mica-display-test-server>)
    set_tests_properties(settings-displays PROPERTIES ENVIRONMENT "QT_QPA_PLATFORM=offscreen" TIMEOUT 60)
endif()
