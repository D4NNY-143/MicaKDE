// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#include "antivirus.h"

#include <QDateTime>
#include <QDir>
#include <QDirIterator>
#include <QFileInfo>
#include <QProcess>
#include <QStandardPaths>
#include <QTimer>

namespace {

// Where the definitions live (packaging/arch/clamav's clamd.conf).
const QString databaseDirectory = QStringLiteral("/var/lib/clamav");

// The daemon and the on-access client: two units, started together.
const QStringList realtimeUnits = { QStringLiteral("clamav-daemon"), QStringLiteral("clamav-clamonacc") };

} // namespace

Antivirus::Antivirus(QObject* parent)
    : QObject(parent)
{
    m_available = !QStandardPaths::findExecutable(QStringLiteral("clamscan")).isEmpty();
    refresh();
}

void Antivirus::refresh()
{
    if (!m_available) {
        emit changed();
        return;
    }
    // The definitions: what freshclam last wrote, and how old it is.
    QString version;
    QString date;
    bool old = true;
    const QDir directory(databaseDirectory);
    const QFileInfoList files = directory.entryInfoList({ QStringLiteral("*.cvd"), QStringLiteral("*.cld") }, QDir::Files);
    QDateTime newest;
    for (const QFileInfo& file : files) {
        if (file.lastModified() > newest) {
            newest = file.lastModified();
        }
    }
    if (!newest.isValid()) {
        emit changed();
        return;
    }
    date = QLocale::system().toString(newest, QLocale::ShortFormat);
    old = newest.daysTo(QDateTime::currentDateTime()) > 7;

    // The signature version, from ClamAV itself ("ClamAV 1.5.4/27655/Sat ...").
    QProcess versionProcess;
    versionProcess.start(QStringLiteral("clamscan"), { QStringLiteral("--version") });
    if (versionProcess.waitForFinished(5000)) {
        const QString text = QString::fromUtf8(versionProcess.readAllStandardOutput()).trimmed();
        const QStringList parts = text.split(u'/');
        if (parts.size() >= 2) {
            version = parts.at(1);
        }
    }

    // The on-access client, through systemd.
    bool realtime = false;
    QProcess stateProcess;
    stateProcess.start(QStringLiteral("systemctl"), { QStringLiteral("is-active"), QStringLiteral("clamav-clamonacc") });
    if (stateProcess.waitForFinished(3000)) {
        realtime = QString::fromUtf8(stateProcess.readAllStandardOutput()).trimmed() == QLatin1String("active");
    }

    setStatus(realtime, old, version, date);
}

void Antivirus::setStatus(bool realtime, bool old, const QString& version, const QString& date)
{
    m_realtime = realtime;
    m_definitionsOld = old;
    m_definitionsVersion = version;
    m_definitionsDate = date;
    emit changed();
}

void Antivirus::setRealtime(bool on)
{
    m_helper = new QProcess(this);
    const QString action = on ? QStringLiteral("start") : QStringLiteral("stop");
    QStringList arguments = { QStringLiteral("systemctl"), action };
    arguments.append(realtimeUnits);
    m_helper->start(QStringLiteral("pkexec"), arguments);
    connect(m_helper, &QProcess::finished, this, [this](int code) {
        m_helper->deleteLater();
        m_helper = nullptr;
        if (code != 0) {
            emit failed(tr("The protection service could not be changed"));
        } else {
            emit finished(m_realtime ? tr("On-access protection turned off") : tr("On-access protection turned on"));
        }
        refresh();
    });
}

void Antivirus::updateDefinitions()
{
    if (m_updating) {
        return;
    }
    m_updating = true;
    emit changed();
    m_helper = new QProcess(this);
    m_helper->start(QStringLiteral("pkexec"), { QStringLiteral("freshclam") });
    connect(m_helper, &QProcess::finished, this, [this](int code) {
        const QString output = QString::fromUtf8(m_helper->readAllStandardOutput() + m_helper->readAllStandardError());
        m_helper->deleteLater();
        m_helper = nullptr;
        m_updating = false;
        if (code == 0) {
            emit finished(output.contains(QLatin1String("is up to date"))
                ? tr("The definitions are up to date") : tr("The definitions were updated"));
        } else {
            emit failed(tr("The definitions could not be updated"));
        }
        refresh();
    });
}

// The scan lists every file, so a count of them gives a real progress bar; on
// a very large tree it is capped and the bar turns indeterminate.
void Antivirus::scan(const QString& path)
{
    if (m_scanning) {
        return;
    }
    m_scanPath = path.isEmpty() ? QDir::homePath() : path;
    m_scanned = 0;
    m_infected = 0;
    m_total = 0;
    m_current.clear();
    m_summary.clear();
    m_threats.clear();
    m_buffer.clear();

    QDirIterator counter(m_scanPath, QDir::Files | QDir::NoDotAndDotDot | QDir::Hidden, QDirIterator::Subdirectories);
    while (counter.hasNext() && m_total < 50000) {
        counter.next();
        ++m_total;
    }
    if (counter.hasNext()) {
        m_total = 0; // too many: no percentage, the count still moves
    }

    const QString executable = QStandardPaths::findExecutable(QStringLiteral("clamscan"));
    if (executable.isEmpty()) {
        emit failed(tr("ClamAV is not installed"));
        return;
    }

    m_scanning = true;
    m_scan = new QProcess(this);
    m_scan->start(executable, scanArguments(m_scanPath));
    connect(m_scan, &QProcess::readyReadStandardOutput, this, [this] {
        m_buffer += QString::fromUtf8(m_scan->readAllStandardOutput());
        int newline = -1;
        while ((newline = m_buffer.indexOf(u'\n')) >= 0) {
            const QString line = m_buffer.left(newline);
            m_buffer.remove(0, newline + 1);
            if (line.endsWith(QLatin1String(": OK"))) {
                ++m_scanned;
                m_current = line.left(line.size() - 4);
            } else if (line.endsWith(QLatin1String(" FOUND"))) {
                ++m_scanned;
                ++m_infected;
                const QString found = line.section(QStringLiteral(": "), 0, -2);
                const QString name = line.section(QStringLiteral(": "), -1).section(u' ', 0, 0);
                m_threats.append(QVariantMap{ { QStringLiteral("path"), found }, { QStringLiteral("name"), name } });
                m_current = found;
            }
        }
        emit changed();
    });
    connect(m_scan, &QProcess::finished, this, [this](int code) {
        const QString rest = QString::fromUtf8(m_scan->readAllStandardOutput());
        if (!rest.isEmpty() && rest.contains(QLatin1String(" FOUND"))) {
            for (const QString& line : rest.split(u'\n')) {
                if (line.endsWith(QLatin1String(" FOUND"))) {
                    ++m_infected;
                    const QString found = line.section(QStringLiteral(": "), 0, -2);
                    const QString name = line.section(QStringLiteral(": "), -1).section(u' ', 0, 0);
                    m_threats.append(QVariantMap{ { QStringLiteral("path"), found }, { QStringLiteral("name"), name } });
                }
            }
        }
        m_scan->deleteLater();
        m_scan = nullptr;
        m_scanning = false;
        m_current.clear();
        if (code == 0) {
            m_summary = tr("No threats found. %1 files checked.").arg(m_scanned);
            emit finished(m_summary);
        } else if (code == 1) {
            m_summary = tr("%n threats found.", "", m_infected);
            emit finished(m_summary);
        } else {
            emit failed(tr("The scan could not be finished"));
        }
        emit changed();
    });
    emit changed();
}

QStringList Antivirus::scanArguments(const QString& path) const
{
    // --stdout so every file arrives while it scans (the progress), the picks
    // are the found ones.
    return { QStringLiteral("-r"), QStringLiteral("--stdout"), QStringLiteral("--no-summary"), path };
}

void Antivirus::cancel()
{
    if (m_scan) {
        m_scan->kill();
    }
}

void Antivirus::forget()
{
    m_threats.clear();
    m_summary.clear();
    m_infected = 0;
    emit changed();
}
