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
install(PROGRAMS mica-cpu-check DESTINATION ${CMAKE_INSTALL_LIBEXECDIR})
# A removable compatibility shim until Mica Secrets replaces external stores.
install(FILES credential-compat/select-backend credential-compat/ensure-backend
    DESTINATION ${CMAKE_INSTALL_LIBEXECDIR}/credential-compat)
# The build-tree compositor uses the same session hook as the installed one.
file(MAKE_DIRECTORY ${CMAKE_BINARY_DIR}/compositor/credential-compat)
configure_file(credential-compat/ensure-backend
    ${CMAKE_BINARY_DIR}/compositor/credential-compat/ensure-backend COPYONLY)
install(FILES mica-gnome-keyring-compat.service mica-kwallet-compat.service
    DESTINATION ${CMAKE_INSTALL_PREFIX}/lib/systemd/user)
if(MICA_BUILD_TOOLS)
    add_test(NAME session.credential-compat
        COMMAND /bin/sh ${CMAKE_CURRENT_SOURCE_DIR}/tests/credential-compat.sh
            ${CMAKE_CURRENT_SOURCE_DIR}/credential-compat/select-backend
            ${CMAKE_CURRENT_SOURCE_DIR}/credential-compat/ensure-backend
            ${CMAKE_CURRENT_SOURCE_DIR}/mica-session-env
            ${CMAKE_CURRENT_SOURCE_DIR}/mica-kwallet-compat.service)
    set_tests_properties(session.credential-compat PROPERTIES TIMEOUT 30)
    add_executable(mica-credential-pending-fixture tests/credential-pending.c)
    set_target_properties(mica-credential-pending-fixture PROPERTIES OUTPUT_NAME ksecretd)
    add_test(NAME session.credential-pending
        COMMAND ${Python3_EXECUTABLE} ${CMAKE_CURRENT_SOURCE_DIR}/tests/credential-pending.py
            ${CMAKE_CURRENT_SOURCE_DIR}/credential-compat/ensure-backend
            $<TARGET_FILE:mica-credential-pending-fixture>)
    set_tests_properties(session.credential-pending PROPERTIES TIMEOUT 30)
endif()
install(FILES ${CMAKE_CURRENT_BINARY_DIR}/mica.desktop DESTINATION ${CMAKE_INSTALL_DATADIR}/wayland-sessions)
install(FILES mica-portals.conf DESTINATION ${CMAKE_INSTALL_DATADIR}/xdg-desktop-portal)
install(FILES mica-session.target DESTINATION ${CMAKE_INSTALL_PREFIX}/lib/systemd/user)
# xdg-desktop-portal-wlr configuration when the desktop is Mica.
install(FILES ${CMAKE_CURRENT_BINARY_DIR}/xdpw-mica.conf DESTINATION /etc/xdg/xdg-desktop-portal-wlr RENAME Mica)
