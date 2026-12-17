// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#pragma once

#include <QObject>
#include <QString>
#include <QStringList>
#include <QVariantList>

class QProcess;

// Settings > Privacy & security > Virus & threat protection: ClamAV.
//
// Three things, like Windows Security's first tile:
//  - on-access protection (clamav-clamonacc, the daemon it needs behind it),
//  - the definitions (freshclam), with their version and date,
//  - a manual scan of a folder (clamscan), with its finds.
//
// The daemon and the updates write under /var: those calls go through pkexec,
// which asks polkit for the password (Mica's own agent draws it). The manual
// scan reads the user's own files, so it runs as the user.
class Antivirus : public QObject {
    Q_OBJECT
    Q_PROPERTY(bool available READ available NOTIFY changed) // clamscan is installed
    Q_PROPERTY(bool realtime READ realtime NOTIFY changed) // on-access protection running
    Q_PROPERTY(bool protectedNow READ protectedNow NOTIFY changed) // the reference's "no action needed"
    Q_PROPERTY(bool definitionsOld READ definitionsOld NOTIFY changed)
    Q_PROPERTY(QString definitionsVersion READ definitionsVersion NOTIFY changed)
    Q_PROPERTY(QString definitionsDate READ definitionsDate NOTIFY changed)
    Q_PROPERTY(bool scanning READ scanning NOTIFY changed)
    Q_PROPERTY(bool working READ working NOTIFY changed) // an update or a scan is running
    Q_PROPERTY(int scanned READ scanned NOTIFY changed)
    Q_PROPERTY(int total READ total NOTIFY changed) // 0: unknown, the bar is indeterminate
    Q_PROPERTY(int infected READ infected NOTIFY changed)
    Q_PROPERTY(QString current READ current NOTIFY changed) // the file being scanned
    Q_PROPERTY(QString summary READ summary NOTIFY changed)
    Q_PROPERTY(QVariantList threats READ threats NOTIFY changed) // [{path, name}]

public:
    explicit Antivirus(QObject* parent = nullptr);

    bool available() const { return m_available; }
    bool realtime() const { return m_realtime; }
    bool protectedNow() const { return m_available && m_realtime && !m_definitionsOld && m_infected == 0; }
    bool definitionsOld() const { return m_definitionsOld; }
    QString definitionsVersion() const { return m_definitionsVersion; }
    QString definitionsDate() const { return m_definitionsDate; }
    bool scanning() const { return m_scanning; }
    bool working() const { return m_scanning || m_updating; }
    int scanned() const { return m_scanned; }
    int total() const { return m_total; }
    int infected() const { return m_infected; }
    QString current() const { return m_current; }
    QString summary() const { return m_summary; }
    QVariantList threats() const { return m_threats; }

    // The definitions' version, the daemon's state.
    Q_INVOKABLE void refresh();
    // On-access protection: starts or stops clamav-clamonacc and its daemon.
    Q_INVOKABLE void setRealtime(bool on);
    // freshclam, through polkit.
    Q_INVOKABLE void updateDefinitions();
    // A manual scan of a folder; empty: the home.
    Q_INVOKABLE void scan(const QString& path);
    Q_INVOKABLE void cancel();
    Q_INVOKABLE void forget(); // empty the list of finds

signals:
    void changed();
    void failed(const QString& message);
    void finished(const QString& message);

private:
    void readVersion();
    void readRealtime();
    void setStatus(bool realtime, bool old, const QString& version, const QString& date);
    QStringList scanArguments(const QString& path) const;

    QProcess* m_scan = nullptr;
    QProcess* m_helper = nullptr;
    bool m_available = false;
    bool m_realtime = false;
    bool m_definitionsOld = true;
    QString m_definitionsVersion;
    QString m_definitionsDate;
    bool m_scanning = false;
    bool m_updating = false;
    int m_scanned = 0;
    int m_total = 0;
    int m_infected = 0;
    QString m_current;
    QString m_summary;
    QVariantList m_threats;
    QString m_scanPath;
    QString m_buffer;
};
