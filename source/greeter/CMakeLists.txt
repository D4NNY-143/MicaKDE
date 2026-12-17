# SPDX-FileCopyrightText: 2026 Brando Giuffrida
# SPDX-License-Identifier: GPL-3.0-or-later

# The built-in greeter: a fullscreen Mica window that talks to greetd.
find_package(Qt6 6.5 REQUIRED COMPONENTS DBus Gui Network Qml Quick)

qt_standard_project_setup(REQUIRES 6.5)

qt_add_executable(mica-greeter
    main.cpp
    greeter.cpp
    greeter.h)

# The alias puts Main.qml at the module's root in the resource
# (:/qt/qml/Mica/Greeter/Main.qml), where loadFromModule looks for it.
set_source_files_properties(qml/Main.qml PROPERTIES QT_RESOURCE_ALIAS Main.qml)

qt_add_qml_module(mica-greeter
    URI Mica.Greeter
    VERSION 1.0
    QML_FILES
        qml/Main.qml)

target_compile_options(mica-greeter PRIVATE -Wall -Wextra)
# The command greetd runs after a successful login: next to the greeter.
target_compile_definitions(mica-greeter PRIVATE
    MICA_SESSION="${CMAKE_INSTALL_FULL_BINDIR}/mica-session")
target_link_libraries(mica-greeter PRIVATE
    Qt6::Quick
    Qt6::Qml
    Qt6::Network
    Qt6::DBus
    Qt6::Gui)

install(TARGETS mica-greeter RUNTIME DESTINATION ${CMAKE_INSTALL_BINDIR})
