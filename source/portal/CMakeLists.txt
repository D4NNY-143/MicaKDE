# SPDX-FileCopyrightText: 2026 Brando Giuffrida
# SPDX-License-Identifier: GPL-3.0-or-later

# Mica's file dialogs for other applications: the file-chooser backend of the
# session (session/mica-portals.conf). Qt Core and D-Bus only: the dialog
# itself is mica-files, which this starts.
find_package(Qt6 6.5 REQUIRED COMPONENTS Core DBus)
qt_standard_project_setup(REQUIRES 6.5)

qt_add_executable(mica-portal src/main.cpp)
target_compile_options(mica-portal PRIVATE -Wall -Wextra)
target_link_libraries(mica-portal PRIVATE Qt6::Core Qt6::DBus)

configure_file(org.freedesktop.impl.portal.desktop.mica.service.in
    ${CMAKE_CURRENT_BINARY_DIR}/org.freedesktop.impl.portal.desktop.mica.service @ONLY)

install(TARGETS mica-portal RUNTIME DESTINATION ${CMAKE_INSTALL_LIBEXECDIR})
install(FILES ${CMAKE_CURRENT_BINARY_DIR}/org.freedesktop.impl.portal.desktop.mica.service
    DESTINATION ${CMAKE_INSTALL_DATADIR}/dbus-1/services)
# The backend has to announce itself, or the frontend doesn't know a provider
# called "mica" exists (session/mica-portals.conf picks it by that name).
install(FILES mica.portal DESTINATION ${CMAKE_INSTALL_DATADIR}/xdg-desktop-portal/portals)
