// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#pragma once

#include "packagemanager.h"

#include <QDateTime>
#include <QObject>
#include <QProcess>
#include <QString>
#include <QList>
#include <QStringList>
#include <QVariantList>

#include <functional>
#include <memory>

// Settings > System > Updates: the system's own package manager, whichever it
// is. Mica has no update service of its own any more. "Look for updates"
// refreshes the package metadata and lists what would be upgraded, "Updates
// installieren" runs a full system upgrade with its hooks and cleans the
// package cache at the end. Everything runs hidden, as root — passwordless
// sudo where it is set up (Mica's machines), pkexec otherwise, so polkit draws
// the password.
class Updates : public QObject {
    Q_OBJECT
    // A package manager was found.
    Q_PROPERTY(bool available READ available NOTIFY changed)
    // Its name, for the page: "pacman", "apt", "dnf", "zypper".
    Q_PROPERTY(QString manager READ manager NOTIFY changed)
    // "idle", "checking", "installing".
    Q_PROPERTY(QString activity READ activity NOTIFY changed)
    Q_PROPERTY(bool busy READ busy NOTIFY changed)
    // While installing: "syncing", "preparing", "downloading", "verifying",
    // "installing", "hooks", "cleaning".
    Q_PROPERTY(QString phase READ phase NOTIFY changed)
    // What is happening, in plain words.
    Q_PROPERTY(QString statusText READ statusText NOTIFY changed)
    // 0 to 100.
    Q_PROPERTY(int progress READ progress NOTIFY changed)
    // How many packages would be upgraded.
    Q_PROPERTY(int count READ count NOTIFY changed)
    // [{name, from, to}]; `from` is empty where the manager does not say it.
    Q_PROPERTY(QVariantList updates READ updates NOTIFY changed)
    // The last completed check.
    Q_PROPERTY(QDateTime lastCheck READ lastCheck NOTIFY changed)
    Q_PROPERTY(bool checked READ checked NOTIFY changed)
    // The last failure, empty when there was none.
    Q_PROPERTY(QString error READ error NOTIFY changed)
    // A package Mica itself runs from was replaced: sign out to finish.
    Q_PROPERTY(bool needsRelogin READ needsRelogin NOTIFY changed)

public:
    explicit Updates(QObject* parent = nullptr);

    bool available() const { return m_manager.valid(); }
    QString manager() const { return m_manager.label; }
    QString activity() const { return m_activity; }
    bool busy() const { return m_activity != QLatin1String("idle"); }
    QString phase() const { return m_phase; }
    QString statusText() const { return m_statusText; }
    int progress() const { return m_progress; }
    int count() const { return int(m_updates.size()); }
    QVariantList updates() const { return m_updates; }
    QDateTime lastCheck() const { return m_lastCheck; }
    bool checked() const { return m_checked; }
    QString error() const { return m_error; }
    bool needsRelogin() const { return m_needsRelogin; }

    // Refresh the metadata and list what can be upgraded.
    Q_INVOKABLE void check();
    // Upgrade, run the hooks, clean the cache.
    Q_INVOKABLE void install();

signals:
    void changed();

private:
    void say(const QString& phase, const QString& status, int progress);
    void setActivity(const QString& activity);
    void runAsRoot(const QStringList& arguments, const QString& was,
        std::function<void(int, const QString&)> done);
    void listUpgradable();
    void parseInstallLine(const QString& line);
    void cleanCache();
    void cleanSchritte(QList<QStringList> schritte);
    void fertigAufraeumen();
    void finishInstall(int code);
    void hookText(const QString& rest);
    static QString aptName(const QString& line, const QString& keyword);
    int aptPercent() const;

    mica::packages::Manager m_manager;
    QString m_activity = QStringLiteral("idle");
    QString m_phase;
    QString m_statusText;
    int m_progress = 0;
    QVariantList m_updates;
    QDateTime m_lastCheck;
    bool m_checked = false;
    QString m_error;
    bool m_needsRelogin = false;

    // While installing.
    int m_totalPackages = 0;
    int m_downloaded = 0;
    int m_currentPercent = 0;
    int m_done = 0;
    bool m_inHooks = false;
    QStringList m_errors;
};
