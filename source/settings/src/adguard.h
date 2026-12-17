// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#pragma once

#include <QObject>
#include <QString>
#include <QVariantList>

#include <functional>

class QNetworkAccessManager;
class QNetworkReply;

// Settings > Privacy & security > AdGuard Home, the DNS filter next to the
// firewall: its own page, its own controls (no web view).
//
// Two halves:
//  - the service, AdGuardHome.service, started, stopped and turned on at boot
//    through the backend's privileged call (passwordless sudo where it is set
//    up, pkexec otherwise);
//  - AdGuard itself, through its HTTP API on 127.0.0.1:3000 (Basic auth): the
//    protection switch, the filter lists, the counters. The panel's login is
//    entered once and kept in ~/.config/mica/mica.conf (adguard-user,
//    adguard-password), like every other choice of Mica's settings.
class AdGuard : public QObject {
    Q_OBJECT
    Q_PROPERTY(bool available READ available NOTIFY changed)
    Q_PROPERTY(bool running READ running NOTIFY changed)
    Q_PROPERTY(bool enabled READ enabled NOTIFY changed)
    Q_PROPERTY(QString address READ address NOTIFY changed)
    Q_PROPERTY(bool busy READ busy NOTIFY changed)
    Q_PROPERTY(QString user READ user NOTIFY changed)
    Q_PROPERTY(bool signedIn READ signedIn NOTIFY changed) // the API answered
    Q_PROPERTY(bool protection READ protection NOTIFY changed) // AdGuard's own switch
    Q_PROPERTY(QString version READ version NOTIFY changed)
    Q_PROPERTY(int queries READ queries NOTIFY changed)
    Q_PROPERTY(int blocked READ blocked NOTIFY changed)
    Q_PROPERTY(QVariantList filters READ filters NOTIFY changed) // [{id, name, enabled, rules}]
    Q_PROPERTY(QString primaryDns READ primaryDns NOTIFY changed) // AdGuard's upstream
    Q_PROPERTY(QString secondaryDns READ secondaryDns NOTIFY changed)

public:
    explicit AdGuard(QObject* parent = nullptr);

    bool available() const { return m_available; }
    bool running() const { return m_running; }
    bool enabled() const { return m_enabled; }
    QString address() const { return m_address; }
    bool busy() const { return m_busy; }
    QString user() const { return m_user; }
    bool signedIn() const { return m_signedIn; }
    bool protection() const { return m_protection; }
    QString version() const { return m_version; }
    int queries() const { return m_queries; }
    int blocked() const { return m_blocked; }
    QVariantList filters() const { return m_filters; }
    QString primaryDns() const { return m_primaryDns; }
    QString secondaryDns() const { return m_secondaryDns; }

    Q_INVOKABLE void refresh();
    // The service.
    Q_INVOKABLE void setRunning(bool on);
    Q_INVOKABLE void setEnabled(bool on);
    // The panel's login, kept in mica.conf.
    Q_INVOKABLE void signIn(const QString& user, const QString& password);
    Q_INVOKABLE void signOut();
    // AdGuard itself, once signed in.
    Q_INVOKABLE void setProtection(bool on);
    Q_INVOKABLE void setFilterEnabled(int id, bool on);
    Q_INVOKABLE void updateFilters();
    // AdGuard is the machine's DNS resolver: it has to run and to come back on
    // its own. The page only chooses where it forwards to.
    Q_INVOKABLE void setDns(const QString& primary, const QString& secondary);

signals:
    void changed();
    void failed(const QString& message);
    void finished(const QString& message);

private:
    void loadCredentials();
    void saveCredentials();
    void service(const QString& action, const QString& message);
    void get(const QString& path, std::function<void(const QVariantMap&)> done);
    void post(const QString& path, const QVariantMap& body, std::function<void(const QVariantMap&)> done);
    void readStatus(const QVariantMap& json);
    void readStats(const QVariantMap& json);
    void readFilters(const QVariantMap& json);
    void readDns(const QVariantMap& json);
    void ensureService();

    QNetworkAccessManager* m_network = nullptr;
    bool m_available = false;
    bool m_running = false;
    bool m_enabled = false;
    bool m_busy = false;
    bool m_signedIn = false;
    bool m_protection = false;
    QString m_address = QStringLiteral("http://127.0.0.1:3000");
    QString m_user;
    QString m_password;
    QString m_version;
    int m_queries = 0;
    int m_blocked = 0;
    QVariantList m_filters;
    QString m_primaryDns;
    QString m_secondaryDns;
    bool m_ensureTried = false;
};
