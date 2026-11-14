# SPDX-FileCopyrightText: 2026 Brando Giuffrida
# SPDX-License-Identifier: GPL-3.0-or-later

# mica-polkit-prompt: the User Account Control dialog (Qt Quick,
# LayerShellQt, Mica.Controls). Built into the agent's directory.

# Also the modules Mica.Controls uses: they are needed here to link them.
set(QT_NO_PRIVATE_MODULE_WARNING ON)
find_package(Qt6 6.5 REQUIRED COMPONENTS DBus Gui GuiPrivate Qml Quick QuickControls2 Svg)
find_package(LayerShellQt REQUIRED)

qt_standard_project_setup(REQUIRES 6.5)

qt_add_executable(mica-polkit-prompt main.cpp request.cpp request.h ../protocol.hpp)
set_target_properties(mica-polkit-prompt PROPERTIES RUNTIME_OUTPUT_DIRECTORY ${CMAKE_CURRENT_BINARY_DIR}/..)

set(PROMPT_QML_FILES qml/Dialog.qml qml/Veil.qml)
foreach(file IN LISTS PROMPT_QML_FILES)
    get_filename_component(name ${file} NAME)
    set_source_files_properties(${file} PROPERTIES QT_RESOURCE_ALIAS ${name})
endforeach()
qt_add_qml_module(mica-polkit-prompt
    URI Mica.Polkit
    VERSION 1.0
    QML_FILES ${PROMPT_QML_FILES})

target_compile_options(mica-polkit-prompt PRIVATE -Wall -Wextra)
target_link_libraries(mica-polkit-prompt PRIVATE
    Qt6::Gui
    Qt6::Qml
    Qt6::Quick
    mica-controls
    mica-controlsplugin
    LayerShellQt::Interface)

install(TARGETS mica-polkit-prompt RUNTIME DESTINATION ${CMAKE_INSTALL_LIBEXECDIR})

# Translations: strings in the code are in English; German, French, Spanish
# and Italian live in i18n/mica-polkit-prompt_{de,fr,es,it}.ts and end up in
# the executable (:/i18n/mica-polkit-prompt_*.qm, see shell/src/language.h).
# After changing texts:
#   cmake --build build --target update_translations
find_package(Qt6 6.7 REQUIRED COMPONENTS LinguistTools)
qt_add_translations(TARGETS mica-polkit-prompt SOURCE_TARGETS mica-polkit-prompt
    TS_FILES ../i18n/mica-polkit-prompt_de.ts ../i18n/mica-polkit-prompt_fr.ts ../i18n/mica-polkit-prompt_es.ts ../i18n/mica-polkit-prompt_it.ts
    RESOURCE_PREFIX /i18n
    LUPDATE_TARGET mica-polkit-prompt_lupdate
    LRELEASE_TARGET mica-polkit-prompt_lrelease
    LUPDATE_OPTIONS -source-language en -no-obsolete -locations none)
