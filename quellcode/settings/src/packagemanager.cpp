// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#include "packagemanager.h"

#include <QFileInfo>
#include <QRegularExpression>

using namespace mica::packages;

namespace {
bool da(const QString& pfad)
{
    return QFileInfo(pfad).isExecutable();
}
} // namespace

Manager Manager::detect()
{
    // MICA_PACKAGE_MANAGER ueberstimmt die Erkennung (Pruefungen, und
    // Systeme, auf denen etwas anderes liegt).
    const QString gewaehlt = QString::fromLocal8Bit(qgetenv("MICA_PACKAGE_MANAGER"));
    if (!gewaehlt.isEmpty()) {
        Manager m;
        if (gewaehlt == QLatin1String("pacman")) {
            m.kind = Kind::Pacman; m.program = QStringLiteral("pacman"); m.label = QStringLiteral("pacman"); return m;
        }
        if (gewaehlt == QLatin1String("apt")) {
            m.kind = Kind::Apt; m.program = QStringLiteral("apt-get"); m.label = QStringLiteral("apt"); return m;
        }
        if (gewaehlt == QLatin1String("dnf")) {
            m.kind = Kind::Dnf; m.program = QStringLiteral("dnf"); m.label = QStringLiteral("dnf"); return m;
        }
        if (gewaehlt == QLatin1String("zypper")) {
            m.kind = Kind::Zypper; m.program = QStringLiteral("zypper"); m.label = QStringLiteral("zypper"); return m;
        }
    }

    Manager m;
    if (da(QStringLiteral("/usr/bin/pacman"))) {
        m.kind = Kind::Pacman;
        m.program = QStringLiteral("pacman");
        m.label = QStringLiteral("pacman");
    } else if (da(QStringLiteral("/usr/bin/apt-get"))) {
        m.kind = Kind::Apt;
        m.program = QStringLiteral("apt-get");
        m.label = QStringLiteral("apt");
    } else if (da(QStringLiteral("/usr/bin/dnf"))) {
        m.kind = Kind::Dnf;
        m.program = QStringLiteral("dnf");
        m.label = QStringLiteral("dnf");
    } else if (da(QStringLiteral("/usr/bin/zypper"))) {
        m.kind = Kind::Zypper;
        m.program = QStringLiteral("zypper");
        m.label = QStringLiteral("zypper");
    }
    return m;
}

QStringList Manager::refresh() const
{
    switch (kind) {
    case Kind::Pacman:
        return { QStringLiteral("-Syy") };
    case Kind::Apt:
        return { QStringLiteral("update") };
    case Kind::Dnf:
        return { QStringLiteral("-q"), QStringLiteral("makecache") };
    case Kind::Zypper:
        return { QStringLiteral("--non-interactive"), QStringLiteral("--quiet"), QStringLiteral("refresh") };
    case Kind::None:
        break;
    }
    return {};
}

QStringList Manager::listOutdated() const
{
    switch (kind) {
    case Kind::Pacman:
        return { QStringLiteral("-Qu") };
    case Kind::Apt:
        return { QStringLiteral("list"), QStringLiteral("--upgradable") };
    case Kind::Dnf:
        return { QStringLiteral("-q"), QStringLiteral("list"), QStringLiteral("--upgrades") };
    case Kind::Zypper:
        return { QStringLiteral("--non-interactive"), QStringLiteral("--quiet"), QStringLiteral("list-updates") };
    case Kind::None:
        break;
    }
    return {};
}

QStringList Manager::upgrade() const
{
    switch (kind) {
    case Kind::Pacman:
        // -Syyuu: Datenbanken auffrischen und alles, auch Rueckstufungen.
        return { QStringLiteral("-Syyuu"), QStringLiteral("--noconfirm"), QStringLiteral("--color"), QStringLiteral("never") };
    case Kind::Apt:
        return { QStringLiteral("-y"), QStringLiteral("full-upgrade") };
    case Kind::Dnf:
        return { QStringLiteral("-y"), QStringLiteral("--color"), QStringLiteral("never"), QStringLiteral("upgrade") };
    case Kind::Zypper:
        return { QStringLiteral("--non-interactive"), QStringLiteral("update") };
    case Kind::None:
        break;
    }
    return {};
}

QStringList Manager::install(const QStringList& packages) const
{
    switch (kind) {
    case Kind::Pacman:
        return QStringList { QStringLiteral("-S"), QStringLiteral("--noconfirm") } + packages;
    case Kind::Apt:
        return QStringList { QStringLiteral("-y"), QStringLiteral("install") } + packages;
    case Kind::Dnf:
        return QStringList { QStringLiteral("-y"), QStringLiteral("install") } + packages;
    case Kind::Zypper:
        return QStringList { QStringLiteral("--non-interactive"), QStringLiteral("install") } + packages;
    case Kind::None:
        break;
    }
    return {};
}

QStringList Manager::remove(const QStringList& packages) const
{
    switch (kind) {
    case Kind::Pacman:
        return QStringList { QStringLiteral("-Rns"), QStringLiteral("--noconfirm") } + packages;
    case Kind::Apt:
        return QStringList { QStringLiteral("-y"), QStringLiteral("remove") } + packages;
    case Kind::Dnf:
        return QStringList { QStringLiteral("-y"), QStringLiteral("remove") } + packages;
    case Kind::Zypper:
        return QStringList { QStringLiteral("--non-interactive"), QStringLiteral("remove") } + packages;
    case Kind::None:
        break;
    }
    return {};
}

QList<QStringList> Manager::clean(bool removedOnly) const
{
    QList<QStringList> cmds;
    switch (kind) {
    case Kind::Pacman: {
        const bool paccache = QFileInfo(QStringLiteral("/usr/bin/paccache")).isExecutable();
        if (paccache) {
            // -rk1: die neueste Fassung behalten; -ruk0: was nicht mehr
            // installiert ist, ganz weg.
            cmds.append({ QStringLiteral("paccache"), QString::fromLatin1(removedOnly ? "-ruk0" : "-rk1") });
        } else {
            cmds.append({ QStringLiteral("pacman"), QStringLiteral("-Sc"), QStringLiteral("--noconfirm") });
        }
        break;
    }
    case Kind::Apt:
        if (!removedOnly) {
            cmds.append({ QStringLiteral("apt-get"), QStringLiteral("-y"), QStringLiteral("clean") });
        }
        cmds.append({ QStringLiteral("apt-get"), QStringLiteral("-y"), QStringLiteral("autoremove") });
        break;
    case Kind::Dnf:
        cmds.append({ QStringLiteral("dnf"), QStringLiteral("-y"), QStringLiteral("autoremove") });
        if (!removedOnly) {
            cmds.append({ QStringLiteral("dnf"), QStringLiteral("-y"), QStringLiteral("clean"), QStringLiteral("all") });
        }
        break;
    case Kind::Zypper:
        cmds.append({ QStringLiteral("zypper"), QStringLiteral("--non-interactive"), QStringLiteral("remove"), QStringLiteral("--clean-deps") });
        if (!removedOnly) {
            cmds.append({ QStringLiteral("zypper"), QStringLiteral("--non-interactive"), QStringLiteral("clean"), QStringLiteral("--all") });
        }
        break;
    case Kind::None:
        break;
    }
    return cmds;
}

QList<QPair<QString, QString>> Manager::environment() const
{
    QList<QPair<QString, QString>> env;
    if (kind == Kind::Apt) {
        // Sonst fragt apt bei Konfigurationsdateien nach.
        env.append({ QStringLiteral("DEBIAN_FRONTEND"), QStringLiteral("noninteractive") });
    }
    return env;
}

bool Manager::parseOutdated(const QString& line, QString* name, QString* from, QString* to) const
{
    const QString t = line.trimmed();
    if (t.isEmpty()) {
        return false;
    }
    switch (kind) {
    case Kind::Pacman: {
        // "bash 5.2.037-1 -> 5.2.037-2"
        static const QRegularExpression re(QStringLiteral(R"(^(\S+)\s+(\S+)\s+->\s+(\S+)$)"));
        const auto m = re.match(t);
        if (!m.hasMatch()) {
            return false;
        }
        *name = m.captured(1);
        *from = m.captured(2);
        *to = m.captured(3);
        return true;
    }
    case Kind::Apt: {
        // "bash/jammy-updates 5.1-6ubuntu1.1 amd64 [upgradable from: 5.1-6ubuntu1]"
        static const QRegularExpression re(
            QStringLiteral(R"(^([^/\s]+)/\S+\s+(\S+)\s+(\S+)\s+\[upgradable from:\s*(\S+?)\])"));
        const auto m = re.match(t);
        if (!m.hasMatch()) {
            return false;
        }
        *name = m.captured(1);
        *to = m.captured(2);
        *from = m.captured(4);
        return true;
    }
    case Kind::Dnf: {
        // "bash.x86_64   5.2.26-5.fc42   updates"  (die alte Fassung steht nicht dabei)
        if (t.startsWith(QLatin1String("Available Upgrades")) || t.startsWith(QLatin1String("Last metadata"))
            || t.startsWith(QLatin1String("Obsoleting")) || t.startsWith(QLatin1String("Security"))) {
            return false;
        }
        static const QRegularExpression re(QStringLiteral(R"(^(\S+)\.\S+\s+(\S+)\s+\S+$)"));
        const auto m = re.match(t);
        if (!m.hasMatch()) {
            return false;
        }
        *name = m.captured(1);
        *from = QString();
        *to = m.captured(2);
        return true;
    }
    case Kind::Zypper: {
        // "v | repo-oss | bash | 5.2-1 | 5.2-2 | x86_64"
        const QStringList teile = t.split(QLatin1Char('|'));
        if (teile.size() < 6) {
            return false;
        }
        *name = teile.at(2).trimmed();
        *from = teile.at(3).trimmed();
        *to = teile.at(4).trimmed();
        // Kopfzeile ("S | Repository | Name | ...") und Trennlinien.
        if (name->isEmpty() || *name == QLatin1String("Name")
            || name->count(QLatin1Char('-')) == name->size()) {
            return false;
        }
        return true;
    }
    case Kind::None:
        break;
    }
    return false;
}

QStringList Manager::steamPackages() const
{
    if (kind == Kind::None) {
        return {};
    }
    return { QStringLiteral("steam") };
}

QStringList Manager::mangoHudPackages() const
{
    switch (kind) {
    case Kind::Pacman:
        return { QStringLiteral("mangohud"), QStringLiteral("lib32-mangohud") };
    case Kind::Apt:
        return { QStringLiteral("mangohud"), QStringLiteral("mangohud:i386") };
    case Kind::Dnf:
        return { QStringLiteral("mangohud"), QStringLiteral("mangohud.i686") };
    case Kind::Zypper:
        return { QStringLiteral("mangohud"), QStringLiteral("mangohud-32bit") };
    case Kind::None:
        break;
    }
    return {};
}
