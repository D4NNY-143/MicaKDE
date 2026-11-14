# SPDX-FileCopyrightText: 2026 Brando Giuffrida
# SPDX-License-Identifier: GPL-3.0-or-later

# File Explorer (mica-files): Qt Quick without Qt Quick Controls, to start
# fast. It reuses shell pieces: installed apps ("Open with"), thumbnails, KDE
# service menus, system actions and the right-click menu component
# (MenuPanel.qml).
find_package(Qt6 6.5 REQUIRED COMPONENTS DBus Gui GuiPrivate Network Qml Quick QuickControls2 Svg)

qt_standard_project_setup(REQUIRES 6.5)

# Optional: the PDF first page in the quick preview (Space).
find_package(Qt6 6.5 QUIET COMPONENTS Pdf PdfQuick)
if(Qt6Pdf_FOUND AND Qt6PdfQuick_FOUND)
    set(FILES_HAVE_PDF TRUE)
endif()
# Optional: videos and sounds playing in the quick preview.
find_package(Qt6 6.5 QUIET COMPONENTS Multimedia)
if(Qt6Multimedia_FOUND)
    set(FILES_HAVE_MEDIA TRUE)
endif()

set(SHELL_SRC ${PROJECT_SOURCE_DIR}/shell/src)

# The Explorer's C++ code, shared by the app and its tests.
add_library(mica-files-core OBJECT
    src/fileops.cpp
    src/fileops.h
    src/foldermodel.cpp
    src/foldermodel.h
    src/peek.cpp
    src/peek.h
    src/picker.cpp
    src/picker.h
    src/places.cpp
    src/places.h
    ${SHELL_SRC}/appmodel.cpp
    ${SHELL_SRC}/appmodel.h
    ${SHELL_SRC}/filethumbnails.cpp
    ${SHELL_SRC}/filethumbnails.h
    ${SHELL_SRC}/iconprovider.h
    ${SHELL_SRC}/links.h
    ${SHELL_SRC}/servicemenus.cpp
    ${SHELL_SRC}/servicemenus.h
    ${SHELL_SRC}/systemactions.cpp
    ${SHELL_SRC}/systemactions.h)
target_include_directories(mica-files-core PUBLIC src ${SHELL_SRC})
target_compile_options(mica-files-core PRIVATE -Wall -Wextra)
if(FILES_HAVE_PDF)
    target_compile_definitions(mica-files-core PUBLIC MICA_FILES_PDF)
endif()
if(FILES_HAVE_MEDIA)
    target_compile_definitions(mica-files-core PUBLIC MICA_FILES_MEDIA)
endif()
target_link_libraries(mica-files-core PUBLIC
    Qt6::DBus
    Qt6::Gui
    Qt6::Network
    Qt6::Qml
    Qt6::Quick
    Qt6::Svg)

qt_add_executable(mica-files src/main.cpp)

set(PEEK_PDF_QML "")
if(FILES_HAVE_PDF)
    set(PEEK_PDF_QML qml/PeekPdf.qml)
endif()
set(PEEK_MEDIA_QML "")
if(FILES_HAVE_MEDIA)
    set(PEEK_MEDIA_QML qml/PeekMedia.qml)
endif()

set(FILES_QML_FILES
    qml/Main.qml
    qml/TabPage.qml
    qml/NavPane.qml
    qml/AddressBar.qml
    qml/CommandBar.qml
    qml/DetailsView.qml
    qml/IconView.qml
    qml/HomePage.qml
    qml/ThisPcPage.qml
    qml/StatusBar.qml
    qml/PickerBar.qml
    qml/MenuLayer.qml
    qml/ToolButton.qml
    qml/FileIcon.qml
    qml/RenameField.qml
    qml/ScrollBar.qml
    qml/PreviewPane.qml
    qml/QuickPeek.qml
    ${PEEK_PDF_QML}
    ${PEEK_MEDIA_QML}
    ${PROJECT_SOURCE_DIR}/shell/qml/MenuPanel.qml)

foreach(file IN LISTS FILES_QML_FILES)
    get_filename_component(name ${file} NAME)
    set_source_files_properties(${file} PROPERTIES QT_RESOURCE_ALIAS ${name})
endforeach()

qt_add_qml_module(mica-files
    URI Mica.Files
    VERSION 1.0
    QML_FILES ${FILES_QML_FILES})

target_compile_options(mica-files PRIVATE -Wall -Wextra)
target_link_libraries(mica-files PRIVATE
    mica-files-core
    mica-controls # Theme, Style (common/)
    mica-controlsplugin
    mica-app) # the mouse's Back and Forward buttons (common/)

# The tests (ctest): copies and moves without a UI, with the cases that must
# never lose data (replace, disk full, type change).
if(MICA_BUILD_TOOLS)
    find_package(Qt6 6.5 REQUIRED COMPONENTS Test)
    qt_add_executable(mica-files-test tests/transfers.cpp)
    target_compile_options(mica-files-test PRIVATE -Wall -Wextra)
    target_link_libraries(mica-files-test PRIVATE mica-files-core Qt6::Test)
    # Fault injection and process interruption at the atomic replacement's
    # syscall boundary, without adding test hooks to the application.
    target_link_options(mica-files-test PRIVATE "LINKER:--wrap=renameat2")
    qt_add_executable(mica-files-peek-test tests/peek.cpp)
    target_link_libraries(mica-files-peek-test PRIVATE mica-files-core Qt6::Test)
    add_test(NAME files-peek COMMAND mica-files-peek-test)
    set_tests_properties(files-peek PROPERTIES ENVIRONMENT "QT_QPA_PLATFORM=offscreen")
    add_test(NAME files-copies COMMAND mica-files-test)
    set_tests_properties(files-copies PROPERTIES ENVIRONMENT "QT_QPA_PLATFORM=offscreen")

    # The views under Qt Quick Test (tests/tst_*.qml), on the QML in qml/:
    # recycled delegates take their state without a fade.
    find_package(Qt6 6.5 REQUIRED COMPONENTS QuickTest)
    qt_add_executable(mica-files-views-test tests/views_test.cpp)
    target_compile_definitions(mica-files-views-test PRIVATE QUICK_TEST_SOURCE_DIR="${CMAKE_CURRENT_SOURCE_DIR}/tests")
    target_compile_options(mica-files-views-test PRIVATE -Wall -Wextra)
    target_link_libraries(mica-files-views-test PRIVATE mica-files-core mica-controls mica-controlsplugin Qt6::QuickTest)
    add_test(NAME files-views COMMAND mica-files-views-test)
    set_tests_properties(files-views PROPERTIES TIMEOUT 120)
endif()

install(TARGETS mica-files RUNTIME DESTINATION ${CMAKE_INSTALL_BINDIR})
install(FILES mica-files.desktop DESTINATION ${CMAKE_INSTALL_DATADIR}/applications)

# Translations: strings in the code are in English; German, French, Spanish
# and Italian live in i18n/mica-files_{de,fr,es,it}.ts and end up in the
# executable (:/i18n/mica-files_*.qm, see shell/src/language.h). After
# changing texts:
#   cmake --build build --target update_translations
find_package(Qt6 6.7 REQUIRED COMPONENTS LinguistTools)
qt_add_translations(TARGETS mica-files SOURCE_TARGETS mica-files mica-files-core mica-controls
    TS_FILES i18n/mica-files_de.ts i18n/mica-files_fr.ts i18n/mica-files_es.ts i18n/mica-files_it.ts
    RESOURCE_PREFIX /i18n
    LUPDATE_TARGET mica-files_lupdate
    LRELEASE_TARGET mica-files_lrelease
    LUPDATE_OPTIONS -source-language en -no-obsolete -locations none)
