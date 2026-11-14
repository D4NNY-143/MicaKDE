# SPDX-FileCopyrightText: 2026 Brando Giuffrida
# SPDX-License-Identifier: GPL-3.0-or-later

# The session: SDDM entry, startup, ties to systemd and the portals.

configure_file(mica-session.in mica-session @ONLY)
configure_file(mica.desktop.in mica.desktop @ONLY)
configure_file(xdpw-mica.conf.in xdpw-mica.conf @ONLY)
# Also next to the compositor in the build directory, where it looks first.
configure_file(mica-session-env ${CMAKE_BINARY_DIR}/compositor/mica-session-env COPYONLY)

install(PROGRAMS ${CMAKE_CURRENT_BINARY_DIR}/mica-session DESTINATION ${CMAKE_INSTALL_BINDIR})
install(PROGRAMS mica-session-env DESTINATION ${CMAKE_INSTALL_LIBEXECDIR})
install(FILES ${CMAKE_CURRENT_BINARY_DIR}/mica.desktop DESTINATION ${CMAKE_INSTALL_DATADIR}/wayland-sessions)
install(FILES mica-portals.conf DESTINATION ${CMAKE_INSTALL_DATADIR}/xdg-desktop-portal)
# The distribution's file-manager defaults (folders, archives, the Recycle
# Bin). This place is read *after* /etc/xdg, so an administrator's own
# mimeapps.list keeps winning; on a machine that has one, these lines are
# added to it (see AENDERUNGEN-Dateimanager.md).
install(FILES mimeapps.list DESTINATION ${CMAKE_INSTALL_DATADIR}/applications)
install(FILES mica-session.target DESTINATION ${CMAKE_INSTALL_PREFIX}/lib/systemd/user)
# xdg-desktop-portal-wlr configuration when the desktop is Mica.
install(FILES ${CMAKE_CURRENT_BINARY_DIR}/xdpw-mica.conf DESTINATION /etc/xdg/xdg-desktop-portal-wlr RENAME Mica)
