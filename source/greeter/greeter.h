// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#pragma once

#include <QByteArray>
#include <QObject>
#include <QString>
#include <QTimer>
#include <QVariantList>

class QJsonObject;
class QLocalSocket;

// The built-in Mica greeter: the user list, the greetd session and the
// authentication flow. The UI is qml/Main.qml, compiled into the binary.
class Greeter : public QObject
{
    Q_OBJECT
    Q_PROPERTY(QVariantList users READ users NOTIFY usersChanged)
    Q_PROPERTY(QString user READ user WRITE setUser NOTIFY userChanged)
    Q_PROPERTY(QString message READ message NOTIFY messageChanged)
    Q_PROPERTY(bool busy READ busy NOTIFY busyChanged)
    Q_PROPERTY(bool failed READ failed NOTIFY failedChanged)

public:
    explicit Greeter(QObject* parent = nullptr);

    QVariantList users() const { return m_users; }
    QString user() const { return m_user; }
    void setUser(const QString& user);
    QString message() const { return m_message; }
    bool busy() const { return m_busy; }
    bool failed() const { return m_failed; }

    Q_INVOKABLE void login(const QString& password);
    Q_INVOKABLE void cancel();

signals:
    void usersChanged();
    void userChanged();
    void messageChanged();
    void busyChanged();
    void failedChanged();
    void succeeded();

private slots:
    void refreshUsers();

private:
    enum class State { Idle, Authenticating, Starting };

    bool connectToGreetd();
    bool send(const QJsonObject& request);
    void createSession();
    void read();
    void handle(const QJsonObject& response);
    void fail(const QString& message);
    void dropSocket();
    void reset();
    void setBusy(bool busy);
    void setFailed(bool failed);
    void setMessage(const QString& message);

    void connectAccountsSignals();
    void fetchAccountUser(const QString& path);
    void loadUsersFromPasswd();
    void applyUsers(const QVariantList& users);

    QLocalSocket* m_socket = nullptr;
    QByteArray m_buffer;
    QTimer m_refreshTimer;
    QVariantList m_users;
    QVariantList m_fetchedUsers;
    QString m_user;
    QString m_password;
    QString m_message;
    State m_state = State::Idle;
    int m_pendingUserReads = 0;
    bool m_busy = false;
    bool m_failed = false;
    bool m_refreshing = false;
};
