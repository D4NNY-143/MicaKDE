// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#pragma once

#include <QObject>
#include <QString>
#include <QVariantList>

#include <functional>

// Settings > Accounts: the signed-in user (name, password) and new users,
// through org.freedesktop.Accounts (AccountsService). The privileged calls ask
// polkit for the password, which Mica's own agent (mica-polkit-agent) asks.
class Accounts : public QObject {
    Q_OBJECT
    Q_PROPERTY(QString loginName READ loginName NOTIFY changed)
    Q_PROPERTY(QString realName READ realName NOTIFY changed)
    Q_PROPERTY(bool administrator READ administrator NOTIFY changed)
    Q_PROPERTY(bool ready READ ready NOTIFY changed)
    // The other local accounts: [{loginName, realName, administrator}]
    Q_PROPERTY(QVariantList others READ others NOTIFY changed)

public:
    explicit Accounts(QObject* parent = nullptr);

    QString loginName() const { return m_loginName; }
    QString realName() const { return m_realName; }
    bool administrator() const { return m_administrator; }
    bool ready() const { return m_ready; }
    QVariantList others() const { return m_others; }

    Q_INVOKABLE void setRealName(const QString& name);
    Q_INVOKABLE void setLoginName(const QString& name);
    Q_INVOKABLE void setPassword(const QString& password);
    Q_INVOKABLE void createUser(const QString& loginName, const QString& realName,
                                const QString& password, bool administrator);
    Q_INVOKABLE void refresh();

signals:
    void changed();
    void failed(const QString& message);
    void finished(const QString& message); // done, with something to tell the user

private:
    void readAll();
    void readUser(const QString& path, const std::function<void(const QString&, const QString&, int)>& then);
    void callUser(const QString& method, const QVariantList& args);
    void callUserOn(const QString& path, const QString& method, const QVariantList& args,
                    std::function<void()> then = {});

    QString m_path; // /org/freedesktop/Accounts/User1000
    QString m_loginName;
    QString m_realName;
    bool m_administrator = false;
    bool m_ready = false;
    QVariantList m_others;
};
