# SPDX-FileCopyrightText: 2026 Brando Giuffrida
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Fedora 44/45 x86_64 Beta or Experimental package. Build exactly the selected Git commit:
#   git archive --format=tar.gz --prefix=mica-0.1.0/ HEAD > SOURCES/mica-0.1.0.tar.gz
#   rpmbuild -bb packaging/fedora/mica.spec --define "_topdir <rpmbuild-dir>" \
#     --define "mica_version <CMake project version>" \
#     --define "mica_commit <full-sha>" --define "mica_short <short-sha>" \
#     --define "mica_count <git-rev-list-count>"
#
# The release includes its Git revision to match pacman's Arch behavior.
%{!?mica_version:%{error:Missing mica_version (read VERSION from CMakeLists.txt)}}
%{!?mica_commit:%global mica_commit unknown}
%{!?mica_short:%global mica_short 0000000}
%{!?mica_count:%global mica_count 0}
%{!?mica_cpu_target:%global mica_cpu_target x86-64-v3}

%if "%{?mica_channel}" == "beta"
Name:           mica
Version:        %{mica_version}
Release:        1%{?dist}
Conflicts:      mica-git
Obsoletes:      mica-git < 1.0.0
%else
Name:           mica-git
Version:        %{mica_version}
Release:        1.%{mica_count}.g%{mica_short}%{?dist}
Conflicts:      mica
%endif
Summary:        Modern Wayland desktop environment with its own Vulkan renderer
License:        GPL-3.0-or-later
URL:            https://github.com/D4NNY-143/MicaKDE
Source0:        mica-%{version}.tar.gz
ExclusiveArch:  x86_64

BuildRequires:  cmake
BuildRequires:  ninja-build
BuildRequires:  cargo
BuildRequires:  rust >= 1.100
BuildRequires:  gcc
BuildRequires:  gcc-c++
BuildRequires:  pkgconf-pkg-config
BuildRequires:  glslc
BuildRequires:  vulkan-headers
BuildRequires:  vulkan-loader-devel
BuildRequires:  wayland-devel
BuildRequires:  wayland-protocols-devel
BuildRequires:  wlroots-devel >= 0.20
BuildRequires:  libxkbcommon-devel
BuildRequires:  pkgconfig(xkbregistry)
BuildRequires:  pixman-devel
BuildRequires:  libinput-devel
BuildRequires:  libdrm-devel
BuildRequires:  mesa-libgbm-devel
BuildRequires:  freetype-devel
BuildRequires:  harfbuzz-devel
BuildRequires:  fontconfig-devel
BuildRequires:  librsvg2-devel
BuildRequires:  cairo-devel
BuildRequires:  zlib-devel
BuildRequires:  pam-devel
BuildRequires:  polkit-devel
BuildRequires:  qt6-qtbase-devel
# foreigntoplevels.cpp and a few others use Qt's private Gui headers. Fedora
# also ships qt6waylandclient_metatypes.json, which qt_add_qml_module reads for
# Qt6::WaylandClient, in this subpackage.
BuildRequires:  qt6-qtbase-private-devel
BuildRequires:  qt6-qtdeclarative-devel
BuildRequires:  qt6-qtsvg-devel
BuildRequires:  qt6-qtwayland-devel
BuildRequires:  qt6-qttools-devel
BuildRequires:  qt6-qtmultimedia-devel
BuildRequires:  layer-shell-qt-devel
BuildRequires:  python3 >= 3.13
BuildRequires:  pipewire-devel
BuildRequires:  wireplumber-devel
# sd-bus: the laptop backlight through logind (docs/brightness.md §5.3), and
# mica-bluetooth (docs/bluetooth.md).
BuildRequires:  systemd-devel

Requires:       wlroots >= 0.20
# Tools required by the installed pacman command even without a build.
Requires:       git
Requires:       curl
Requires:       sudo
Requires:       util-linux
# Settings > Updates runs pacman in the user's terminal (docs/updates.md
# §6.3): xdg-terminal-exec picks it, Konsole when there is none.
Requires:       xdg-terminal-exec
Requires:       xdg-utils
Requires:       rpm
Requires:       dnf5
Requires:       qt6-qtbase
Requires:       qt6-qtdeclarative
Requires:       qt6-qtsvg
Requires:       qt6-qtwayland
Requires:       layer-shell-qt
Requires:       pam
Requires:       polkit
Requires:       python3 >= 3.13
Requires:       xorg-x11-server-Xwayland
Requires:       pipewire
Requires:       wireplumber
Requires:       bsdtar
Requires:       hicolor-icon-theme
# Mica uses Breeze for its default icons.
Requires:       breeze-icon-theme
# ScreenCast and Screenshot use the wlr backend selected in mica-portals.conf.
Requires:       xdg-desktop-portal-wlr

# Public, attested binary downloads (curl + cosign) and local RPM build fallback.
# Keep the build toolchain optional for systems using prebuilt releases.
# curl and python3 are hard requirements of the Beta updater.
# Cosign is an optional verification prerequisite, separately bootstrapped
# from the official Sigstore release as documented in installation.md.
# No GitHub CLI is required by pacman for public alpha releases.
Recommends:     rpm-build
Recommends:     dnf5-plugins
Recommends:     xdg-desktop-portal-gtk
Recommends:     NetworkManager
Recommends:     bluez
Recommends:     konsole
Recommends:     udisks2
Recommends:     kf6-kimageformats
Recommends:     qt6-qtmultimedia
Recommends:     power-profiles-daemon

%description
Mica is an experimental Wayland desktop environment with a custom compositor,
Vulkan renderer, Qt Quick shell, file manager, settings, and lock screen.

%prep
%autosetup -n mica-%{version}

%build
# Use RPM's interpreter path so generated shebangs have a resolvable dependency.
%cmake -G Ninja \
    %{?mica_ccache:-DCMAKE_C_COMPILER_LAUNCHER=ccache} \
    %{?mica_ccache:-DCMAKE_CXX_COMPILER_LAUNCHER=ccache} \
    -DPython3_EXECUTABLE=%{__python3} \
    -DMICA_CPU_TARGET=%{mica_cpu_target} \
    -DCMAKE_INSTALL_LIBEXECDIR=libexec/mica \
    -DMICA_BUILD_TOOLS=OFF \
    -DMICA_PACKAGE_COMMIT=%{mica_commit}
%cmake_build

%install
%cmake_install
install -Dm755 packaging/pacman %{buildroot}%{_bindir}/pacman
install -Dm755 packaging/pacman-beta %{buildroot}%{_libexecdir}/mica/pacman-beta
install -Dm644 packaging/verify-attestation.py %{buildroot}%{_libexecdir}/mica/verify-attestation.py
install -Dm755 packaging/pacman-state %{buildroot}%{_libexecdir}/mica/pacman-state

%files
%license LICENSE
%doc README.md
%{_bindir}/mica-*
%{_libexecdir}/mica/
%{_datadir}/applications/mica-*.desktop
%{_datadir}/wayland-sessions/mica.desktop
%{_datadir}/xdg-desktop-portal/mica-portals.conf
%{_datadir}/mica/
%{_prefix}/lib/systemd/user/mica-session.target
%{_prefix}/lib/systemd/user/mica-gnome-keyring-compat.service
%{_prefix}/lib/systemd/user/mica-kwallet-compat.service
%{_prefix}/lib/udev/rules.d/70-mica-i2c.rules
%{_prefix}/lib/modules-load.d/mica-i2c.conf
%config(noreplace) /etc/pam.d/mica-lock
%config(noreplace) /etc/xdg/xdg-desktop-portal-wlr/Mica

%changelog
* Wed Dec 17 2026 Mica contributors <d4nny-143@users.noreply.github.com> - 0.2.0-1
- Initial experimental Fedora RPM packaging
