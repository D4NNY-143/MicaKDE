// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#include "greeter.h"

#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusObjectPath>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QLocalSocket>
#include <QTimer>
#include <QVariantMap>

#include <pwd.h>

#include <algorithm>
#include <cstring>
#include <utility>

namespace {

QString shellOf(const passwd* pw)
{
    return QString::fromLocal8Bit(pw->pw_shell ? pw->pw_shell : "");
}

bool isLoginUser(const passwd* pw)
{
    if (!pw || pw->pw_uid < 1000 || pw->pw_uid == 65534) {
        return false;
    }
    const QString shell = shellOf(pw);
    return !shell.isEmpty() && !shell.endsWith(QLatin1String("nologin"))
        && !shell.endsWith(QLatin1String("/false"));
}

QString realNameOf(const passwd* pw)
{
    const QString gecos = QString::fromLocal8Bit(pw->pw_gecos ? pw->pw_gecos : "");
    const QString real = gecos.section(u',', 0, 0).trimmed();
    return real.isEmpty() ? QString::fromLocal8Bit(pw->pw_name) : real;
}

int compareUsers(const QVariant& a, const QVariant& b)
{
    const QVariantMap left = a.toMap();
    const QVariantMap right = b.toMap();
    const int byRealName = left.value(QStringLiteral("realName")).toString().localeAwareCompare(
        right.value(QStringLiteral("realName")).toString());
    if (byRealName != 0) {
        return byRealName;
    }
    return left.value(QStringLiteral("name")).toString().localeAwareCompare(
        right.value(QStringLiteral("name")).toString());
}

} // namespace

Greeter::Greeter(QObject* parent)
    : QObject(parent)
{
    // The passwd list shows at once; AccountsService replaces it when it
    // answers, and stays authoritative from then on.
    loadUsersFromPasswd();
    connectAccountsSignals();
    m_refreshTimer.setInterval(10000);
    connect(&m_refreshTimer, &QTimer::timeout, this, &Greeter::refreshUsers);
    m_refreshTimer.start();
    refreshUsers();
}

void Greeter::loadUsersFromPasswd()
{
    QVariantList users;
    setpwent();
    while (passwd* pw = getpwent()) {
        if (!isLoginUser(pw)) {
            continue;
        }
        QVariantMap entry;
        entry.insert(QStringLiteral("name"), QString::fromLocal8Bit(pw->pw_name));
        entry.insert(QStringLiteral("realName"), realNameOf(pw));
        entry.insert(QStringLiteral("uid"), static_cast<uint>(pw->pw_uid));
        users.append(entry);
    }
    endpwent();
    applyUsers(users);
}

void Greeter::applyUsers(const QVariantList& users)
{
    QVariantList sorted = users;
    std::sort(sorted.begin(), sorted.end(), [](const QVariant& a, const QVariant& b) {
        return compareUsers(a, b) < 0;
    });

    if (m_users == sorted) {
        return;
    }
    m_users = sorted;

    bool selectedPresent = false;
    for (const QVariant& user : std::as_const(m_users)) {
        if (user.toMap().value(QStringLiteral("name")).toString() == m_user) {
            selectedPresent = true;
            break;
        }
    }
    if (!selectedPresent) {
        const QString selected = m_users.isEmpty()
            ? QString()
            : m_users.first().toMap().value(QStringLiteral("name")).toString();
        if (selected != m_user) {
            m_user = selected;
            emit userChanged();
        }
    }
    emit usersChanged();
}

void Greeter::connectAccountsSignals()
{
    QDBusConnection bus = QDBusConnection::systemBus();
    if (!bus.isConnected()) {
        return;
    }
    // A user added or removed while the greeter waits: reread the list now.
    // The timer still covers an AccountsService that starts later.
    bus.connect(QStringLiteral("org.freedesktop.Accounts"),
        QStringLiteral("/org/freedesktop/Accounts"),
        QStringLiteral("org.freedesktop.Accounts"), QStringLiteral("UserAdded"), this,
        SLOT(refreshUsers()));
    bus.connect(QStringLiteral("org.freedesktop.Accounts"),
        QStringLiteral("/org/freedesktop/Accounts"),
        QStringLiteral("org.freedesktop.Accounts"), QStringLiteral("UserDeleted"), this,
        SLOT(refreshUsers()));
}

void Greeter::refreshUsers()
{
    if (m_refreshing) {
        return;
    }
    QDBusConnection bus = QDBusConnection::systemBus();
    if (!bus.isConnected()) {
        loadUsersFromPasswd();
        return;
    }
    m_refreshing = true;
    QDBusMessage message = QDBusMessage::createMethodCall(
        QStringLiteral("org.freedesktop.Accounts"),
        QStringLiteral("/org/freedesktop/Accounts"),
        QStringLiteral("org.freedesktop.Accounts"), QStringLiteral("ListCachedUsers"));
    // A greeter must not wait long for a bus that is up but not answering:
    // the passwd list is already on screen.
    auto* watcher = new QDBusPendingCallWatcher(bus.asyncCall(message, 3000), this);
    connect(watcher, &QDBusPendingCallWatcher::finished, this,
        [this](QDBusPendingCallWatcher* watcher) {
            watcher->deleteLater();
            const QDBusPendingReply<QList<QDBusObjectPath>> reply = *watcher;
            const QList<QDBusObjectPath> paths = reply.value();
            if (reply.isError() || paths.isEmpty()) {
                m_refreshing = false;
                loadUsersFromPasswd();
                return;
            }
            m_fetchedUsers.clear();
            m_pendingUserReads = paths.size();
            for (const QDBusObjectPath& path : paths) {
                fetchAccountUser(path.path());
            }
        });
}

void Greeter::fetchAccountUser(const QString& path)
{
    QDBusMessage message = QDBusMessage::createMethodCall(
        QStringLiteral("org.freedesktop.Accounts"), path,
        QStringLiteral("org.freedesktop.DBus.Properties"), QStringLiteral("GetAll"));
    message << QStringLiteral("org.freedesktop.Accounts.User");
    auto* watcher = new QDBusPendingCallWatcher(
        QDBusConnection::systemBus().asyncCall(message, 3000), this);
    connect(watcher, &QDBusPendingCallWatcher::finished, this,
        [this](QDBusPendingCallWatcher* watcher) {
            watcher->deleteLater();
            const QDBusPendingReply<QVariantMap> reply = *watcher;
            if (!reply.isError()) {
                const QVariantMap properties = reply.value();
                const QString name = properties.value(QStringLiteral("UserName")).toString();
                const bool systemAccount =
                    properties.value(QStringLiteral("SystemAccount")).toBool();
                if (!systemAccount && !name.isEmpty()) {
                    const QString realName =
                        properties.value(QStringLiteral("RealName")).toString();
                    QVariantMap entry;
                    entry.insert(QStringLiteral("name"), name);
                    entry.insert(QStringLiteral("realName"),
                        realName.isEmpty() ? name : realName);
                    entry.insert(QStringLiteral("iconFile"),
                        properties.value(QStringLiteral("IconFile")).toString());
                    m_fetchedUsers.append(entry);
                }
            }
            if (m_pendingUserReads > 0) {
                --m_pendingUserReads;
            }
            if (m_pendingUserReads == 0) {
                m_refreshing = false;
                if (m_fetchedUsers.isEmpty()) {
                    loadUsersFromPasswd();
                } else {
                    applyUsers(m_fetchedUsers);
                }
            }
        });
}

void Greeter::setUser(const QString& user)
{
    if (m_user == user) {
        return;
    }
    m_user = user;
    emit userChanged();
}

void Greeter::setBusy(bool busy)
{
    if (m_busy == busy) {
        return;
    }
    m_busy = busy;
    emit busyChanged();
}

void Greeter::setFailed(bool failed)
{
    if (m_failed == failed) {
        return;
    }
    m_failed = failed;
    emit failedChanged();
}

void Greeter::setMessage(const QString& message)
{
    if (m_message == message) {
        return;
    }
    m_message = message;
    emit messageChanged();
}

void Greeter::reset()
{
    m_state = State::Idle;
    m_password.clear();
    dropSocket();
    setBusy(false);
    setFailed(false);
}

void Greeter::fail(const QString& message)
{
    m_state = State::Idle;
    m_password.clear();
    dropSocket();
    setMessage(message);
    setFailed(true);
    setBusy(false);
}

void Greeter::dropSocket()
{
    m_buffer.clear();
    if (!m_socket) {
        return;
    }
    m_socket->disconnect(this);
    m_socket->deleteLater();
    m_socket = nullptr;
}

bool Greeter::connectToGreetd()
{
    if (m_socket && m_socket->state() == QLocalSocket::ConnectedState) {
        return true;
    }
    dropSocket();
    const QString path = qEnvironmentVariable("GREETD_SOCK");
    if (path.isEmpty()) {
        setMessage(tr("greetd is not running"));
        setFailed(true);
        return false;
    }
    m_socket = new QLocalSocket(this);
    connect(m_socket, &QLocalSocket::readyRead, this, &Greeter::read);
    connect(m_socket, &QLocalSocket::disconnected, this, [this] {
        const bool starting = m_state == State::Starting;
        m_state = State::Idle;
        m_password.clear();
        dropSocket();
        setBusy(false);
        if (!starting) {
            setMessage(tr("greetd closed the connection"));
            setFailed(true);
        }
    });
    connect(m_socket, &QLocalSocket::errorOccurred, this, [this](QLocalSocket::LocalSocketError error) {
        if (error == QLocalSocket::PeerClosedError || m_state == State::Starting) {
            return; // disconnected reports the former, the session takes over on the latter
        }
        fail(error == QLocalSocket::ServerNotFoundError ? tr("greetd is not running")
                                                        : tr("Cannot reach greetd"));
    });
    m_socket->connectToServer(path);
    return m_socket != nullptr;
}

bool Greeter::send(const QJsonObject& request)
{
    if (!m_socket || m_socket->state() != QLocalSocket::ConnectedState) {
        fail(tr("Cannot reach greetd"));
        return false;
    }
    const QByteArray payload = QJsonDocument(request).toJson(QJsonDocument::Compact);
    const quint32 length = static_cast<quint32>(payload.size());
    QByteArray frame;
    frame.append(reinterpret_cast<const char*>(&length), sizeof(length)); // native order, as greetd
    frame.append(payload);
    if (m_socket->write(frame) != frame.size()) {
        fail(tr("Cannot reach greetd"));
        return false;
    }
    return true;
}

void Greeter::createSession()
{
    if (m_state != State::Authenticating || !m_socket) {
        return; // cancelled while the connection was being opened
    }
    QJsonObject create;
    create.insert(QStringLiteral("type"), QStringLiteral("create_session"));
    create.insert(QStringLiteral("username"), m_user);
    send(create);
}

void Greeter::read()
{
    if (!m_socket) {
        return;
    }
    m_buffer.append(m_socket->readAll());
    while (m_buffer.size() >= static_cast<int>(sizeof(quint32))) {
        quint32 length = 0;
        memcpy(&length, m_buffer.constData(), sizeof(length));
        // A greetd response is a few hundred bytes: anything larger is not a
        // frame we can trust, and keeps the arithmetic below in range.
        if (length > 64 * 1024 * 1024) {
            fail(tr("Invalid response from greetd"));
            return;
        }
        const quint64 frameSize = sizeof(length) + length;
        if (static_cast<quint64>(m_buffer.size()) < frameSize) {
            break;
        }
        const QByteArray payload = m_buffer.mid(sizeof(length), static_cast<int>(length));
        m_buffer.remove(0, static_cast<int>(frameSize));
        QJsonParseError error;
        const QJsonDocument document = QJsonDocument::fromJson(payload, &error);
        if (error.error != QJsonParseError::NoError || !document.isObject()) {
            fail(tr("Invalid response from greetd"));
            return;
        }
        handle(document.object());
        if (!m_socket) {
            return; // handle() failed and closed the connection
        }
    }
}

void Greeter::handle(const QJsonObject& response)
{
    const QString type = response.value(QStringLiteral("type")).toString();

    if (type == QLatin1String("auth_message")) {
        const QString kind = response.value(QStringLiteral("auth_message_type")).toString();
        const QString text = response.value(QStringLiteral("auth_message")).toString();
        if (!text.isEmpty()) {
            setMessage(text);
        }
        QJsonObject answer;
        answer.insert(QStringLiteral("type"), QStringLiteral("post_auth_message_response"));
        // The greeter has one password field: it answers the secret prompt
        // with it. Informative messages get an empty response, as greetd
        // expects (the response is optional).
        if (kind == QLatin1String("secret") || kind == QLatin1String("visible")) {
            answer.insert(QStringLiteral("response"), m_password);
        }
        send(answer);
        return;
    }

    if (type == QLatin1String("error")) {
        const QString description = response.value(QStringLiteral("description")).toString();
        fail(description.isEmpty() ? tr("Login failed") : description);
        return;
    }

    if (type != QLatin1String("success")) {
        return;
    }

    if (m_state == State::Authenticating) {
        m_state = State::Starting;
        setFailed(false);
        setMessage(tr("Starting Mica…"));
        QJsonObject start;
        start.insert(QStringLiteral("type"), QStringLiteral("start_session"));
        start.insert(QStringLiteral("cmd"), QJsonArray { QStringLiteral(MICA_SESSION) });
        start.insert(QStringLiteral("env"), QJsonArray {
            QStringLiteral("XDG_SESSION_TYPE=wayland"),
            QStringLiteral("XDG_SESSION_DESKTOP=Mica-Desktop"),
            QStringLiteral("XDG_CURRENT_DESKTOP=Mica-Desktop"),
            QStringLiteral("DESKTOP_SESSION=mica"),
        });
        send(start);
        return;
    }

    if (m_state == State::Starting) {
        m_password.clear();
        setBusy(false);
        emit succeeded();
    }
}

void Greeter::login(const QString& password)
{
    if (m_state != State::Idle) {
        return;
    }
    if (m_user.isEmpty()) {
        setMessage(tr("No user selected"));
        setFailed(true);
        return;
    }
    if (password.isEmpty()) {
        setMessage(tr("Enter your password"));
        setFailed(true);
        return;
    }
    m_password = password;
    setBusy(true);
    setFailed(false);
    setMessage(QString());
    m_state = State::Authenticating;
    if (!connectToGreetd()) {
        m_state = State::Idle;
        setBusy(false);
        return;
    }
    if (m_socket->state() == QLocalSocket::ConnectedState) {
        createSession();
        return;
    }
    // connectToServer is asynchronous: send create_session once connected.
    connect(m_socket, &QLocalSocket::connected, this, &Greeter::createSession,
        Qt::SingleShotConnection);
}

void Greeter::cancel()
{
    if (m_state == State::Authenticating || m_state == State::Starting) {
        QJsonObject request;
        request.insert(QStringLiteral("type"), QStringLiteral("cancel_session"));
        if (send(request) && m_socket) {
            m_socket->flush();
        }
    }
    reset();
    setMessage(QString());
}
