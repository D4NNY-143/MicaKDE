// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#include "accounts.h"

#include <QDBusConnection>
#include <QDBusInterface>
#include <QDBusMessage>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QDBusReply>

#include <pwd.h>
#include <unistd.h>

namespace {

const QString service = QStringLiteral("org.freedesktop.Accounts");
const QString root = QStringLiteral("/org/freedesktop/Accounts");
const QString userInterface = QStringLiteral("org.freedesktop.Accounts.User");
const QString properties = QStringLiteral("org.freedesktop.DBus.Properties");

QVariant readProperty(const QString& objectPath, const QString& name)
{
    QDBusInterface iface(service, objectPath, properties, QDBusConnection::systemBus());
    const QDBusMessage reply = iface.call(QStringLiteral("Get"), userInterface, name);
    if (reply.type() == QDBusMessage::ErrorMessage || reply.arguments().isEmpty()) {
        qWarning("mica-settings: reading %s failed: %s", qPrintable(name), qPrintable(reply.errorMessage()));
        return {};
    }
    return qvariant_cast<QDBusVariant>(reply.arguments().first()).variant();
}

} // namespace

Accounts::Accounts(QObject* parent)
    : QObject(parent)
{
    refresh();
}

void Accounts::refresh()
{
    QString login = qEnvironmentVariable("USER");
    if (login.isEmpty()) {
        if (const passwd* pw = getpwuid(getuid())) {
            login = QString::fromLocal8Bit(pw->pw_name);
        }
    }
    QDBusInterface accounts(service, root, service, QDBusConnection::systemBus());
    const QDBusMessage found = accounts.call(QStringLiteral("FindUserByName"), login);
    if (found.type() == QDBusMessage::ErrorMessage || found.arguments().isEmpty()) {
        qWarning("mica-settings: no account for %s: %s", qPrintable(login), qPrintable(found.errorMessage()));
        return;
    }
    m_path = found.arguments().first().value<QDBusObjectPath>().path();
    m_loginName = readProperty(m_path, QStringLiteral("UserName")).toString();
    m_realName = readProperty(m_path, QStringLiteral("RealName")).toString();
    m_administrator = readProperty(m_path, QStringLiteral("AccountType")).toInt() == 1;
    m_ready = true;

    QVariantList list;
    const QDBusMessage users = accounts.call(QStringLiteral("ListCachedUsers"));
    if (users.type() != QDBusMessage::ErrorMessage && !users.arguments().isEmpty()) {
        for (const QDBusObjectPath& path : users.arguments().first().value<QList<QDBusObjectPath>>()) {
            if (path.path() == m_path) {
                continue;
            }
            QVariantMap entry;
            entry.insert(QStringLiteral("loginName"), readProperty(path.path(), QStringLiteral("UserName")));
            entry.insert(QStringLiteral("realName"), readProperty(path.path(), QStringLiteral("RealName")));
            entry.insert(QStringLiteral("administrator"), readProperty(path.path(), QStringLiteral("AccountType")).toInt() == 1);
            list.append(entry);
        }
    }
    m_others = list;
    emit changed();
}

// A privileged change on the user's own account: polkit asks for the password
// (interactive), which Mica's agent draws.
void Accounts::callUser(const QString& method, const QVariantList& args)
{
    callUserOn(m_path, method, args);
}

void Accounts::callUserOn(const QString& path, const QString& method, const QVariantList& args,
                          std::function<void()> then)
{
    if (path.isEmpty()) {
        emit failed(tr("No account"));
        return;
    }
    QDBusMessage call = QDBusMessage::createMethodCall(service, path, userInterface, method);
    call.setArguments(args);
    call.setInteractiveAuthorizationAllowed(true);
    auto* watcher = new QDBusPendingCallWatcher(QDBusConnection::systemBus().asyncCall(call, 120000), this);
    connect(watcher, &QDBusPendingCallWatcher::finished, this, [this, then](QDBusPendingCallWatcher* w) {
        const QDBusPendingReply<> reply = *w;
        w->deleteLater();
        if (reply.isError()) {
            emit failed(reply.error().message());
            return;
        }
        if (then) {
            then();
        }
    });
}

void Accounts::setRealName(const QString& name)
{
    const QString clean = name.trimmed();
    if (clean.isEmpty()) {
        return;
    }
    callUser(QStringLiteral("SetRealName"), { clean });
    m_realName = clean;
    emit changed();
    emit finished(tr("Your name was changed"));
}

void Accounts::setLoginName(const QString& name)
{
    const QString clean = name.trimmed();
    if (clean.isEmpty()) {
        return;
    }
    callUser(QStringLiteral("SetUserName"), { clean });
    m_loginName = clean;
    emit changed();
    emit finished(tr("Your username was changed"));
}

void Accounts::setPassword(const QString& password)
{
    if (password.isEmpty()) {
        return;
    }
    callUser(QStringLiteral("SetPassword"), { password, QString() });
    emit finished(tr("Your password was changed"));
}

void Accounts::createUser(const QString& loginName, const QString& realName,
                          const QString& password, bool administrator)
{
    const QString login = loginName.trimmed();
    if (login.isEmpty()) {
        emit failed(tr("A username is needed"));
        return;
    }
    QDBusMessage call = QDBusMessage::createMethodCall(service, root, service, QStringLiteral("CreateUser"));
    call.setArguments({ login, realName.trimmed(), administrator ? 1 : 0 });
    call.setInteractiveAuthorizationAllowed(true);
    auto* watcher = new QDBusPendingCallWatcher(QDBusConnection::systemBus().asyncCall(call, 120000), this);
    connect(watcher, &QDBusPendingCallWatcher::finished, this, [this, password](QDBusPendingCallWatcher* w) {
        const QDBusPendingReply<QDBusObjectPath> reply = *w;
        w->deleteLater();
        if (reply.isError()) {
            emit failed(reply.error().message());
            return;
        }
        const QString path = reply.value().path();
        if (password.isEmpty()) {
            emit finished(tr("The account was created"));
            refresh();
            return;
        }
        callUserOn(path, QStringLiteral("SetPassword"), { password, QString() }, [this] {
            emit finished(tr("The account was created"));
            refresh();
        });
    });
}
