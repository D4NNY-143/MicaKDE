// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#include "adguard.h"
#include "privileged.h"

#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QJsonDocument>
#include <QJsonObject>
#include <QNetworkAccessManager>
#include <QNetworkReply>
#include <QNetworkRequest>
#include <QProcess>
#include <QStandardPaths>
#include <QUrl>

namespace {

const QString unit = QStringLiteral("AdGuardHome.service");
const QString installation = QStringLiteral("/opt/AdGuardHome/AdGuardHome");
const QString userKey = QStringLiteral("adguard-user");
const QString passwordKey = QStringLiteral("adguard-password");

QString configPath()
{
    return QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation) + QStringLiteral("/mica/mica.conf");
}

QString readFile(const QString& path)
{
    QFile file(path);
    return file.open(QIODevice::ReadOnly) ? QString::fromUtf8(file.readAll()) : QString();
}

bool systemctl(const QString& verb, const QString& what)
{
    QProcess process;
    process.start(QStringLiteral("systemctl"), { verb, what });
    if (!process.waitForFinished(3000)) {
        return false;
    }
    return process.exitCode() == 0;
}

} // namespace

AdGuard::AdGuard(QObject* parent)
    : QObject(parent)
{
    m_available = QFile::exists(installation)
        && (QFile::exists(QStringLiteral("/etc/systemd/system/") + unit)
            || QFile::exists(QStringLiteral("/usr/lib/systemd/system/") + unit));
    m_network = new QNetworkAccessManager(this);
    loadCredentials();
    refresh();
}

void AdGuard::loadCredentials()
{
    for (const QString& line : readFile(configPath()).split(u'\n')) {
        const QString trimmed = line.trimmed();
        if (trimmed.startsWith(userKey + u'=')) {
            m_user = trimmed.mid(userKey.size() + 1).trimmed();
        } else if (trimmed.startsWith(passwordKey + u'=')) {
            m_password = trimmed.mid(passwordKey.size() + 1).trimmed();
        }
    }
}

// The two keys, left where the Settings app writes its own.
void AdGuard::saveCredentials()
{
    const QString path = configPath();
    QStringList lines = readFile(path).split(u'\n');
    while (!lines.isEmpty() && lines.last().trimmed().isEmpty()) {
        lines.removeLast();
    }
    auto replace = [&lines](const QString& key, const QString& value) {
        bool found = false;
        for (QString& line : lines) {
            if (line.trimmed().startsWith(key + u'=')) {
                line = key + u'=' + value;
                found = true;
            }
        }
        if (!found) {
            lines.append(key + u'=' + value);
        }
    };
    replace(userKey, m_user);
    replace(passwordKey, m_password);
    QDir().mkpath(QFileInfo(path).absolutePath());
    QFile file(path);
    if (file.open(QIODevice::WriteOnly | QIODevice::Truncate | QIODevice::Text)) {
        file.write((lines.join(u'\n') + u'\n').toUtf8());
    }
}

void AdGuard::refresh()
{
    m_address = QStringLiteral("http://127.0.0.1:3000");
    if (!m_available) {
        m_signedIn = false;
        emit changed();
        return;
    }
    QProcess active;
    active.start(QStringLiteral("systemctl"), { QStringLiteral("is-active"), unit });
    if (active.waitForFinished(3000)) {
        m_running = QString::fromUtf8(active.readAllStandardOutput()).trimmed() == QLatin1String("active");
    }
    m_enabled = systemctl(QStringLiteral("is-enabled"), unit);
    if (!m_running || m_user.isEmpty()) {
        m_signedIn = false;
        emit changed();
        return;
    }
    ensureService();
    // The panel's own picture of itself.
    get(QStringLiteral("/control/status"), [this](const QVariantMap& json) { readStatus(json); });
    get(QStringLiteral("/control/dns_info"), [this](const QVariantMap& json) { readDns(json); });
    get(QStringLiteral("/control/stats"), [this](const QVariantMap& json) { readStats(json); });
    get(QStringLiteral("/control/filtering/status"), [this](const QVariantMap& json) { readFilters(json); });
}

void AdGuard::readStatus(const QVariantMap& json)
{
    m_signedIn = !json.isEmpty();
    m_protection = json.value(QStringLiteral("protection_enabled")).toBool();
    m_version = json.value(QStringLiteral("version")).toString();
    emit changed();
}

void AdGuard::readStats(const QVariantMap& json)
{
    m_queries = json.value(QStringLiteral("num_dns_queries")).toInt();
    m_blocked = json.value(QStringLiteral("num_blocked_filtering")).toInt();
    emit changed();
}

// AdGuard Home is this machine's DNS resolver: an off AdGuard is a machine
// without DNS. It is turned on and kept on without asking, once per run.
void AdGuard::ensureService()
{
    if (m_ensureTried || !m_available || (m_running && m_enabled)) {
        return;
    }
    m_ensureTried = true;
    m_busy = true;
    emit changed();
    runPrivileged(this, { QStringLiteral("systemctl"), QStringLiteral("enable"), QStringLiteral("--now"), unit },
                  [this](int, const QString&) {
                      m_busy = false;
                      refresh();
                  });
}

void AdGuard::readDns(const QVariantMap& json)
{
    const QVariantList upstreams = json.value(QStringLiteral("upstream_dns")).toList();
    m_primaryDns = upstreams.value(0).toString();
    m_secondaryDns = upstreams.value(1).toString();
    emit changed();
}

void AdGuard::setDns(const QString& primary, const QString& secondary)
{
    QStringList upstreams;
    if (!primary.trimmed().isEmpty()) {
        upstreams << primary.trimmed();
    }
    if (!secondary.trimmed().isEmpty()) {
        upstreams << secondary.trimmed();
    }
    if (upstreams.isEmpty()) {
        emit failed(tr("A DNS server has to be given"));
        return;
    }
    m_primaryDns = upstreams.value(0);
    m_secondaryDns = upstreams.value(1);
    emit changed();
    QVariantList list;
    for (const QString& server : upstreams) {
        list.append(server);
    }
    post(QStringLiteral("/control/dns_config"), { { QStringLiteral("upstream_dns"), list } },
         [this](const QVariantMap&) {
             emit finished(tr("The DNS servers were set"));
             refresh();
         });
}

void AdGuard::readFilters(const QVariantMap& json)
{
    QVariantList list;
    for (const QVariant& entry : json.value(QStringLiteral("filters")).toList()) {
        const QVariantMap filter = entry.toMap();
        list.append(QVariantMap{
            { QStringLiteral("id"), filter.value(QStringLiteral("id")) },
            { QStringLiteral("name"), filter.value(QStringLiteral("name")) },
            { QStringLiteral("enabled"), filter.value(QStringLiteral("enabled")) },
            { QStringLiteral("rules"), filter.value(QStringLiteral("rules_count")) },
            { QStringLiteral("url"), filter.value(QStringLiteral("url")) },
        });
    }
    m_filters = list;
    emit changed();
}

void AdGuard::get(const QString& path, std::function<void(const QVariantMap&)> done)
{
    QNetworkRequest request(QUrl(m_address + path));
    request.setRawHeader("Authorization", "Basic " + (m_user + u':' + m_password).toUtf8().toBase64());
    QNetworkReply* reply = m_network->get(request);
    connect(reply, &QNetworkReply::finished, this, [reply, done] {
        const QByteArray body = reply->readAll();
        const int code = reply->attribute(QNetworkRequest::HttpStatusCodeAttribute).toInt();
        reply->deleteLater();
        if (code != 200) {
            done({});
            return;
        }
        QVariantMap json;
        const QJsonDocument document = QJsonDocument::fromJson(body);
        if (document.isObject()) {
            json = document.object().toVariantMap();
        } else if (document.isArray()) {
            json.insert(QStringLiteral("filters"), document.toVariant());
        }
        done(json);
    });
}

void AdGuard::post(const QString& path, const QVariantMap& body, std::function<void(const QVariantMap&)> done)
{
    QNetworkRequest request(QUrl(m_address + path));
    request.setHeader(QNetworkRequest::ContentTypeHeader, QStringLiteral("application/json"));
    request.setRawHeader("Authorization", "Basic " + (m_user + u':' + m_password).toUtf8().toBase64());
    QNetworkReply* reply = m_network->post(request, QJsonDocument(QJsonObject::fromVariantMap(body)).toJson());
    connect(reply, &QNetworkReply::finished, this, [reply, done] {
        const QByteArray data = reply->readAll();
        const int code = reply->attribute(QNetworkRequest::HttpStatusCodeAttribute).toInt();
        reply->deleteLater();
        if (code < 200 || code >= 300) {
            done({});
            return;
        }
        QVariantMap json;
        const QJsonDocument document = QJsonDocument::fromJson(data);
        if (document.isObject()) {
            json = document.object().toVariantMap();
        }
        done(json);
    });
}

void AdGuard::service(const QString& action, const QString& message)
{
    if (m_busy) {
        return;
    }
    m_busy = true;
    emit changed();
    runPrivileged(this, { QStringLiteral("systemctl"), action, unit }, [this, message](int code, const QString&) {
        m_busy = false;
        if (code == 0) {
            emit finished(message);
        } else {
            emit failed(tr("AdGuard Home could not be changed"));
        }
        refresh();
    });
}

void AdGuard::setRunning(bool on)
{
    service(on ? QStringLiteral("start") : QStringLiteral("stop"),
            on ? tr("AdGuard Home is running") : tr("AdGuard Home is stopped"));
}

void AdGuard::setEnabled(bool on)
{
    service(on ? QStringLiteral("enable") : QStringLiteral("disable"),
            on ? tr("AdGuard Home starts with the system") : tr("AdGuard Home does not start with the system"));
}

void AdGuard::signIn(const QString& user, const QString& password)
{
    m_user = user.trimmed();
    m_password = password;
    saveCredentials();
    emit changed();
    refresh();
}

void AdGuard::signOut()
{
    m_user.clear();
    m_password.clear();
    saveCredentials();
    m_signedIn = false;
    emit changed();
}

void AdGuard::setProtection(bool on)
{
    m_protection = on;
    emit changed();
    post(QStringLiteral("/control/status"), { { QStringLiteral("protection_enabled"), on } },
         [this, on](const QVariantMap& json) {
             if (json.isEmpty()) {
                 emit failed(tr("AdGuard Home did not accept the change"));
                 return;
             }
             emit finished(on ? tr("The filter is on") : tr("The filter is off"));
         });
}

void AdGuard::setFilterEnabled(int id, bool on)
{
    // set_url takes the list's address and name together with the new state.
    QString url;
    QString name;
    for (const QVariant& entry : std::as_const(m_filters)) {
        const QVariantMap filter = entry.toMap();
        if (filter.value(QStringLiteral("id")).toInt() == id) {
            url = filter.value(QStringLiteral("url")).toString();
            name = filter.value(QStringLiteral("name")).toString();
        }
    }
    post(QStringLiteral("/control/filtering/set_url"),
         { { QStringLiteral("url"), url },
           { QStringLiteral("data"), QVariantMap{ { QStringLiteral("enabled"), on },
                                                  { QStringLiteral("name"), name },
                                                  { QStringLiteral("url"), url } } } },
         [this](const QVariantMap& json) {
             if (json.isEmpty()) {
                 emit failed(tr("The filter list could not be changed"));
                 return;
             }
             emit finished(tr("The filter list was changed"));
             refresh();
         });
}

void AdGuard::updateFilters()
{
    if (m_busy) {
        return;
    }
    m_busy = true;
    emit changed();
    post(QStringLiteral("/control/filtering/refresh"), { { QStringLiteral("whitelist"), false } },
         [this](const QVariantMap& json) {
             m_busy = false;
             if (json.isEmpty()) {
                 emit failed(tr("The filter lists could not be updated"));
                 return;
             }
             emit finished(tr("The filter lists are up to date"));
             refresh();
         });
}
