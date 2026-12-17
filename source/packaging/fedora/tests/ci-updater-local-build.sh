#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Run only as root in a disposable Fedora 44/45 CI container without Mica
# installed. Exercises the updater with real Git, DNF5 and RPM.
set -euo pipefail

test "$(id -u)" -eq 0
work=$(mktemp -d)
release=$(rpm --eval '%{?fedora}')
case "$release" in 44|45) ;; *) echo "Unsupported Fedora CI release: $release" >&2; exit 1 ;; esac
cleanup() {
    dnf remove -y mica-git >/dev/null 2>&1 || true
    rm -rf -- "$work"
}
trap cleanup EXIT
export XDG_CACHE_HOME="$work/cache" XDG_CONFIG_HOME="$work/config"
mkdir -p "$work/source/packaging/fedora" "$work/bin"

# The CI container is already root: make sudo delegate, while ALL DNF and RPM
# operations still run for real. This isolates the test from sudoers policy.
printf '#!/bin/sh\nexec "$@"\n' > "$work/bin/sudo"
chmod +x "$work/bin/sudo"
export PATH="$work/bin:$PATH"

cat > "$work/source/CMakeLists.txt" <<'CMAKE'
project(mica
    VERSION 0.1.0
)
CMAKE
cat > "$work/source/packaging/fedora/ci-marker" <<'MARKER'
#!/bin/sh
echo mica-fedora-updater-ci
MARKER
chmod +x "$work/source/packaging/fedora/ci-marker"
cat > "$work/source/packaging/fedora/mica.spec" <<'SPEC'
%{!?mica_version:%{error:Missing mica_version}}
%{!?mica_short:%global mica_short 0000000}
%{!?mica_count:%global mica_count 0}
Name:           mica-git
Version:        %{mica_version}
Release:        1.%{mica_count}.g%{mica_short}%{?dist}
Summary:        Disposable Fedora updater integration test package
License:        MIT
# Shell-only fixture: Fedora's automatic debugsource package would be empty.
%global debug_package %{nil}
Source0:        mica-%{version}.tar.gz
BuildRequires:  bash

%description
Disposable Mica RPM fixture, never shipped to users.

%prep
%autosetup -n mica-%{version}

%build
:

%install
install -Dm755 packaging/fedora/ci-marker %{buildroot}%{_bindir}/mica-ci-marker

%files
%{_bindir}/mica-ci-marker
SPEC
git -C "$work/source" init -q -b main
git -C "$work/source" config user.name "Mica CI"
git -C "$work/source" config user.email "mica-ci@example.invalid"
git -C "$work/source" add .
git -C "$work/source" commit -qm 'Create isolated RPM fixture'
old_sha=$(git -C "$work/source" rev-parse HEAD)
# Commit another payload revision so the updater must perform a real downgrade.
cat > "$work/source/packaging/fedora/ci-marker" <<'MARKER'
#!/bin/sh
echo mica-fedora-updater-ci-v2
MARKER
chmod +x "$work/source/packaging/fedora/ci-marker"
git -C "$work/source" add .
git -C "$work/source" commit -qm 'Update RPM fixture payload'
new_sha=$(git -C "$work/source" rev-parse HEAD)

# Use the actual installed script from this commit, not a mocked runner.
sh packaging/mica-update --source "$work/source" --commit "$new_sha" --build --jobs 1
test "$(/usr/bin/mica-ci-marker)" = 'mica-fedora-updater-ci-v2'
rpm -q --qf '%{VERSION}-%{RELEASE}\n' mica-git | grep -Eq "^0[.]1[.]0-1[.]2[.]g${new_sha:0:7}[.]fc${release}$"
test "$(find "$XDG_CACHE_HOME/mica-update/packages" -maxdepth 1 -name 'mica-git-*.x86_64.rpm' | wc -l)" -eq 1

# An identical selected revision must be a no-op without --force.
if sh packaging/mica-update --check --source "$work/source" --commit "$new_sha"; then
    echo "Expected --check to report the fixture is already installed" >&2
    exit 1
fi

# Force should exercise the DNF5 reinstall path with the exact same NEVRA.
sh packaging/mica-update --force --build --source "$work/source" --commit "$new_sha"
test "$(/usr/bin/mica-ci-marker)" = 'mica-fedora-updater-ci-v2'

# The updater's own --commit path must downgrade the installed RPM.
sh packaging/mica-update --source "$work/source" --commit "$old_sha" --build --jobs 1
test "$(/usr/bin/mica-ci-marker)" = 'mica-fedora-updater-ci'
rpm -q --qf '%{VERSION}-%{RELEASE}\n' mica-git | grep -Eq "^0[.]1[.]0-1[.]1[.]g${old_sha:0:7}[.]fc${release}$"

# Upgrading again must restore the newer payload and preserve both RPMs.
sh packaging/mica-update --source "$work/source" --commit "$new_sha" --build --jobs 1
test "$(/usr/bin/mica-ci-marker)" = 'mica-fedora-updater-ci-v2'
rpm -q --qf '%{VERSION}-%{RELEASE}\n' mica-git | grep -Eq "^0[.]1[.]0-1[.]2[.]g${new_sha:0:7}[.]fc${release}$"
test "$(find "$XDG_CACHE_HOME/mica-update/packages" -maxdepth 1 -name 'mica-git-*.x86_64.rpm' | wc -l)" -eq 2
echo ":: Fedora updater local-build, force-reinstall, downgrade and upgrade passed"
