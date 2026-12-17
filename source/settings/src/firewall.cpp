// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#include "firewall.h"
#include "privileged.h"

#include <QFile>
#include <QProcess>
#include <QStandardPaths>

namespace {

QString readFile(const QString& path)
{
    QFile file(path);
    return file.open(QIODevice::ReadOnly) ? QString::fromUtf8(file.readAll()) : QString();
}

// The value of "KEY=value" in a configuration file, quotes stripped.
QString value(const QString& text, const QString& key)
{
    for (const QString& line : text.split(u'\n')) {
        const QString trimmed = line.trimmed();
        if (trimmed.startsWith(key + u'=')) {
            return trimmed.mid(key.size() + 1).remove(u'"').trimmed();
        }
    }
    return {};
}

// The policies, as the page names them.
QString policyName(const QString& policy)
{
    const QString lower = policy.toLower();
    if (lower == QLatin1String("drop")) {
        return QStringLiteral("drop");
    }
    if (lower == QLatin1String("accept")) {
        return QStringLiteral("accept");
    }
    if (lower == QLatin1String("reject")) {
        return QStringLiteral("reject");
    }
    return lower;
}

} // namespace

Firewall::Firewall(QObject* parent)
    : QObject(parent)
{
    m_available = !QStandardPaths::findExecutable(QStringLiteral("ufw")).isEmpty();
    refresh();
}

void Firewall::refresh()
{
    if (!m_available) {
        emit changed();
        return;
    }
    // Whether it runs, and its default policies: both files are readable.
    m_enabled = value(readFile(QStringLiteral("/etc/ufw/ufw.conf")), QStringLiteral("ENABLED"))
                    .compare(QLatin1String("yes"), Qt::CaseInsensitive) == 0;
    const QString defaults = readFile(QStringLiteral("/etc/default/ufw"));
    m_incoming = policyName(value(defaults, QStringLiteral("DEFAULT_INPUT_POLICY")));
    m_outgoing = policyName(value(defaults, QStringLiteral("DEFAULT_OUTPUT_POLICY")));

    // The rules UFW wrote, one "### tuple ### action proto port from any to in"
    // per line.
    QVariantList rules;
    const QString userRules = readFile(QStringLiteral("/etc/ufw/user.rules"));
    for (const QString& line : userRules.split(u'\n')) {
        const QString trimmed = line.trimmed();
        if (!trimmed.startsWith(QLatin1String("### tuple ###"))) {
            continue;
        }
        const QStringList parts = trimmed.section(QStringLiteral("### tuple ###"), 1).trimmed().split(u' ', Qt::SkipEmptyParts);
        if (parts.size() < 7) {
            continue;
        }
        rules.append(QVariantMap{
            { QStringLiteral("action"), parts.at(0) },
            { QStringLiteral("proto"), parts.at(1) },
            { QStringLiteral("port"), parts.at(2) },
            { QStringLiteral("from"), parts.at(3) },
            { QStringLiteral("direction"), parts.at(6) },
        });
    }
    m_rules = rules;
    emit changed();
}

void Firewall::setEnabled(bool on)
{
    if (m_busy) {
        return;
    }
    m_busy = true;
    emit changed();
    // --force: no "this may disrupt your connection" question (there is no
    // terminal to answer it on).
    QStringList arguments = { QStringLiteral("ufw") };
    if (on) {
        arguments << QStringLiteral("--force");
    }
    arguments << (on ? QStringLiteral("enable") : QStringLiteral("disable"));
    runPrivileged(this, arguments, [this, on](int code, const QString&) {
        m_busy = false;
        if (code == 0) {
            m_enabled = on;
            emit finished(on ? tr("The firewall is on") : tr("The firewall is off"));
        } else {
            emit failed(tr("The firewall could not be changed"));
        }
        refresh();
    });
}

// "ufw allow 53/tcp" and "ufw delete allow 53/tcp": the same page adds and
// removes a rule, so the port, the protocol and the verdict are what it needs.
void Firewall::changeRule(const QString& port, const QString& proto, bool allow, bool remove)
{
    const QString cleanPort = port.trimmed();
    if (cleanPort.isEmpty() || m_busy) {
        return;
    }
    m_busy = true;
    emit changed();
    const QString verdict = allow ? QStringLiteral("allow") : QStringLiteral("deny");
    QStringList arguments = { QStringLiteral("ufw") };
    if (remove) {
        arguments << QStringLiteral("delete");
    }
    arguments << verdict << (cleanPort + u'/' + proto);
    runPrivileged(this, arguments, [this, remove](int code, const QString&) {
        m_busy = false;
        if (code == 0) {
            emit finished(remove ? tr("The rule was removed") : tr("The rule was added"));
        } else {
            emit failed(remove ? tr("The rule could not be removed") : tr("The rule could not be added"));
        }
        refresh();
    });
}

void Firewall::addRule(const QString& port, const QString& proto, bool allow)
{
    changeRule(port, proto, allow, false);
}

void Firewall::removeRule(const QString& port, const QString& proto, bool allow)
{
    changeRule(port, proto, allow, true);
}
