// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#pragma once

#include <QObject>
#include <QStringList>
#include <QVariantList>
#include <QVariantMap>

#include "packagemanager.h"

class QProcess;

// Gaming (docs/gaming.md): MangoHud, and the Proton builds, as Settings >
// Gaming, with every Proton source people use — Proton-CachyOS (recommended),
// Proton-GE, Proton-EM, Proton-Wineland, DW-Proton and Proton-RTSP — with
// their versions to pick from, the CPU variant chosen automatically, a "look
// for updates", the download, removal and "make it the standard". Valve's
// Proton is not published as an archive: it comes with Steam, so those builds
// are taken over from Steam's folder instead.
class Gaming : public QObject {
    Q_OBJECT
    Q_PROPERTY(bool mangoHud READ mangoHud NOTIFY changed)
    // The sources, [{id, name, description, downloadable}].
    Q_PROPERTY(QVariantList sources READ sources NOTIFY changed)
    // The versions of the source `versionsOf`, newest first:
    // [{tag, date, size, url, sha, installed}].
    Q_PROPERTY(QVariantList versions READ versions NOTIFY changed)
    Q_PROPERTY(QString versionsOf READ versionsOf NOTIFY changed)
    // Proton builds Steam brought along, to take over: [{dir, name, version}].
    Q_PROPERTY(QVariantList steamBuilds READ steamBuilds NOTIFY changed)
    // What is installed: [{dir, name, version, source, isDefault, update}].
    Q_PROPERTY(QVariantList tools READ tools NOTIFY changed)
    Q_PROPERTY(bool busy READ busy NOTIFY changed)
    Q_PROPERTY(QString progress READ progress NOTIFY changed)
    // Steam itself: without it the Proton builds are useless.
    Q_PROPERTY(bool steam READ steam NOTIFY changed)
    // While "look for updates" runs.
    Q_PROPERTY(bool checking READ checking NOTIFY changed)
    // The launch options the switches below add up to.
    Q_PROPERTY(QString launchOptions READ launchOptions NOTIFY changed)
    Q_PROPERTY(QVariantList options READ options NOTIFY changed)

public:
    explicit Gaming(QObject* parent = nullptr);

    bool mangoHud() const { return m_mangoHud; }
    bool steam() const { return m_steam; }
    QVariantList sources() const { return m_sources; }
    QVariantList versions() const { return m_versions; }
    QString versionsOf() const { return m_versionsOf; }
    QVariantList steamBuilds() const { return m_steamBuilds; }
    QVariantList tools() const { return m_tools; }
    bool busy() const { return m_busy; }
    QString progress() const { return m_progress; }
    bool checking() const { return m_checking; }
    QString launchOptions() const;
    QVariantList options() const { return m_options; }

public slots:
    Q_INVOKABLE void refresh();
    // Steam selbst: ohne es nuetzen die Proton-Builds nichts.
    Q_INVOKABLE void installSteam();
    Q_INVOKABLE void installMangoHud();
    Q_INVOKABLE void removeMangoHud();

    // The versions of one source, newest first (also fills `versions`).
    Q_INVOKABLE void loadVersions(const QString& source);
    // One version of one source: download, check, unpack.
    Q_INVOKABLE void installVersion(const QString& source, const QString& tag);
    // The newest version — what the source card's button does.
    Q_INVOKABLE void installNewest(const QString& source);
    // Look for newer versions of everything installed.
    Q_INVOKABLE void checkUpdates();
    // A Proton Steam brought along, into Steam's compatibility tools.
    Q_INVOKABLE void adoptSteamBuild(const QString& dir);

    Q_INVOKABLE void removeTool(const QString& dir);
    Q_INVOKABLE void setDefault(const QString& dir);
    Q_INVOKABLE void copyLaunchOptions();
    Q_INVOKABLE void setOption(const QString& id, bool on);

signals:
    void changed();
    void failed(const QString& message);
    void finished(const QString& message);
    void copied();

private:
    void begin();
    void end();
    QString directory() const;
    void readTools();
    void readDefault();
    bool writeDefault(const QString& name);
    void readSteamBuilds();
    void readOptions();
    // The files of one release of `repo`: the best match among `suffixes`
    // (first one that exists wins), or empty.
    static QVariantList fetchVersions(const QString& repo, const QStringList& suffixes);

    mica::packages::Manager m_manager;
    bool m_steam = false;
    bool m_mangoHud = false;
    bool m_busy = false;
    bool m_checking = false;
    QString m_progress;
    QString m_versionsOf;
    QVariantList m_sources;
    QVariantList m_versions;
    QVariantList m_steamBuilds;
    QVariantList m_tools;
    QVariantList m_options;
    QProcess* m_process = nullptr;
    QString m_default;
};
