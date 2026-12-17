// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#pragma once

#include <QObject>
#include <QString>
#include <QVariantList>

// Settings > Network & internet > Ethernet: what Linux lets you set on the
// card that nothing else here does (the firewall and the DNS filter have
// their own pages).
//
// Reading goes through ethtool and ip; writing (offloads, ring buffers, the
// MTU, Wake-on-LAN, Energy-Efficient Ethernet) needs root and goes through
// privileged.h, so it doesn't ask when sudo is set up without a password.
class Ethernet : public QObject {
    Q_OBJECT
    Q_PROPERTY(QString device READ device NOTIFY changed)
    // [{label, value}]: speed, duplex, auto-negotiation, link, driver...
    Q_PROPERTY(QVariantList linkInfo READ linkInfo NOTIFY changed)
    // The offloads ethtool -k lists, top level only: [{name, label, enabled, fixed}]
    Q_PROPERTY(QVariantList features READ features NOTIFY changed)
    Q_PROPERTY(bool ringSupported READ ringSupported NOTIFY changed)
    Q_PROPERTY(int ringRx READ ringRx NOTIFY changed)
    Q_PROPERTY(int ringTx READ ringTx NOTIFY changed)
    Q_PROPERTY(int ringRxMax READ ringRxMax NOTIFY changed)
    Q_PROPERTY(int ringTxMax READ ringTxMax NOTIFY changed)
    Q_PROPERTY(bool coalesceSupported READ coalesceSupported NOTIFY changed)
    Q_PROPERTY(int coalesceRx READ coalesceRx NOTIFY changed)
    Q_PROPERTY(int coalesceTx READ coalesceTx NOTIFY changed)
    Q_PROPERTY(bool wolSupported READ wolSupported NOTIFY changed)
    Q_PROPERTY(bool wol READ wol NOTIFY changed)
    Q_PROPERTY(bool eeeSupported READ eeeSupported NOTIFY changed)
    Q_PROPERTY(bool eee READ eee NOTIFY changed)
    Q_PROPERTY(int mtu READ mtu NOTIFY changed)
    Q_PROPERTY(bool busy READ busy NOTIFY changed)

public:
    explicit Ethernet(QObject* parent = nullptr);

    QString device() const { return m_device; }
    QVariantList linkInfo() const { return m_link; }
    QVariantList features() const { return m_features; }
    bool ringSupported() const { return m_ringSupported; }
    int ringRx() const { return m_ringRx; }
    int ringTx() const { return m_ringTx; }
    int ringRxMax() const { return m_ringRxMax; }
    int ringTxMax() const { return m_ringTxMax; }
    bool coalesceSupported() const { return m_coalesceSupported; }
    int coalesceRx() const { return m_coalesceRx; }
    int coalesceTx() const { return m_coalesceTx; }
    bool wolSupported() const { return m_wolSupported; }
    bool wol() const { return m_wol; }
    bool eeeSupported() const { return m_eeeSupported; }
    bool eee() const { return m_eee; }
    int mtu() const { return m_mtu; }
    bool busy() const { return m_busy; }

    Q_INVOKABLE void setDevice(const QString& device);
    Q_INVOKABLE void refresh();
    Q_INVOKABLE void setFeature(const QString& name, bool on);
    Q_INVOKABLE void setRing(int rx, int tx);
    Q_INVOKABLE void setCoalesce(int rxUsecs, int txUsecs);
    Q_INVOKABLE void setWol(bool on);
    Q_INVOKABLE void setEee(bool on);
    Q_INVOKABLE void setMtu(int mtu);

signals:
    void changed();
    void failed(const QString& message);
    void finished(const QString& message);

private:
    void read();
    void write(const QStringList& arguments, const QString& message);

    QString m_device;
    QVariantList m_link;
    QVariantList m_features;
    bool m_ringSupported = false;
    int m_ringRx = 0;
    int m_ringTx = 0;
    int m_ringRxMax = 0;
    int m_ringTxMax = 0;
    bool m_coalesceSupported = false;
    int m_coalesceRx = 0;
    int m_coalesceTx = 0;
    bool m_wolSupported = false;
    bool m_wol = false;
    bool m_eeeSupported = false;
    bool m_eee = false;
    int m_mtu = 1500;
    bool m_busy = false;
};
