// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#pragma once

#include <QObject>
#include <QString>
#include <QVariantList>

// Settings > Privacy & security > Firewall & network protection: UFW.
//
// UFW keeps its state in files anyone can read (/etc/ufw/ufw.conf tells
// whether it runs, /etc/default/ufw the default policies, /etc/ufw/user.rules
// the rules it installed), so the page shows the real firewall without asking
// for a password. Turning it on or off does need root: that goes through
// pkexec, which asks polkit for the password.
class Firewall : public QObject {
    Q_OBJECT
    Q_PROPERTY(bool available READ available NOTIFY changed) // ufw is installed
    Q_PROPERTY(bool enabled READ enabled NOTIFY changed)
    Q_PROPERTY(QString incoming READ incoming NOTIFY changed) // drop, accept...
    Q_PROPERTY(QString outgoing READ outgoing NOTIFY changed)
    Q_PROPERTY(bool busy READ busy NOTIFY changed)
    // [{action, proto, port, from, direction}]
    Q_PROPERTY(QVariantList rules READ rules NOTIFY changed)

public:
    explicit Firewall(QObject* parent = nullptr);

    bool available() const { return m_available; }
    bool enabled() const { return m_enabled; }
    QString incoming() const { return m_incoming; }
    QString outgoing() const { return m_outgoing; }
    bool busy() const { return m_busy; }
    QVariantList rules() const { return m_rules; }

    Q_INVOKABLE void refresh();
    Q_INVOKABLE void setEnabled(bool on);
    // "ufw allow 53/tcp" / "ufw delete allow 53/tcp".
    Q_INVOKABLE void addRule(const QString& port, const QString& proto, bool allow);
    Q_INVOKABLE void removeRule(const QString& port, const QString& proto, bool allow);

signals:
    void changed();
    void failed(const QString& message);
    void finished(const QString& message);

private:
    void changeRule(const QString& port, const QString& proto, bool allow, bool remove);

    bool m_available = false;
    bool m_enabled = false;
    QString m_incoming;
    QString m_outgoing;
    bool m_busy = false;
    QVariantList m_rules;
};
