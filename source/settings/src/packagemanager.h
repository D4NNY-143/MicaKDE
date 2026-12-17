// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#pragma once

#include <QList>
#include <QPair>
#include <QString>
#include <QStringList>

// What the system's package manager is and how to talk to it (docs/updates.md).
//
// Mica runs on Arch, Debian/Ubuntu and Fedora, so Settings must not call one
// of them directly: everything that installs, removes or upgrades goes through
// here. Detected once, at start: pacman on Arch, apt on Debian/Ubuntu, dnf on
// Fedora, zypper on openSUSE — whatever is there.
//
// The commands are only *arguments*: the tool itself is `program`, run as root
// by the caller (see privileged.h).
namespace mica::packages {

enum class Kind { Pacman, Apt, Dnf, Zypper, None };

class Manager {
public:
    Kind kind = Kind::None;
    QString program; // "pacman", "apt-get", "dnf", "zypper"
    QString label; // "pacman", "apt", "dnf", "zypper" — what the page calls it

    static Manager detect();
    bool valid() const { return kind != Kind::None; }

    // Refresh the package metadata.
    QStringList refresh() const;
    // List what can be upgraded (no root needed).
    QStringList listOutdated() const;
    // A full system upgrade.
    QStringList upgrade() const;
    QStringList install(const QStringList& packages) const;
    QStringList remove(const QStringList& packages) const;
    // Cleaning the package cache: one command per entry.
    QList<QStringList> clean(bool removedOnly) const;

    // Environment the tool needs (apt must not ask questions).
    QList<QPair<QString, QString>> environment() const;

    // Is this line of `listOutdated`'s output a package? Fills the fields it
    // knows; `to` is always set when the line is one.
    bool parseOutdated(const QString& line, QString* name, QString* from, QString* to) const;

    // The MangoHud packages this distribution has (they differ: 32-bit
    // support is a separate package everywhere).
    QStringList mangoHudPackages() const;

    // Steam heisst ueberall gleich; nur die Quellen sind je Distribution
    // andere (multilib, non-free, RPM Fusion).
    QStringList steamPackages() const;
};

} // namespace mica::packages
