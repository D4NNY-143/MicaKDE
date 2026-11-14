// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#include "ethernet.h"
#include "privileged.h"

#include <QProcess>
#include <QRegularExpression>

namespace {

QString run(const QString& program, const QStringList& arguments, int timeout = 5000)
{
    QProcess process;
    process.start(program, arguments);
    if (!process.waitForFinished(timeout)) {
        return {};
    }
    return QString::fromUtf8(process.readAllStandardOutput());
}

// "Speed: 1000Mb/s" -> "1000Mb/s"
QString field(const QString& text, const QString& key)
{
    for (const QString& line : text.split(u'\n')) {
        const QString trimmed = line.trimmed();
        if (trimmed.startsWith(key + u':')) {
            return trimmed.mid(key.size() + 1).trimmed();
        }
    }
    return {};
}

// "tcp-segmentation-offload: on" -> on; the sub-features (indented) stay out.
bool onOff(const QString& value, bool* fixed = nullptr)
{
    if (fixed) {
        *fixed = value.contains(QLatin1String("[fixed]"));
    }
    return value.startsWith(QLatin1String("on"));
}

QString readableName(const QString& key)
{
    // rx-checksumming -> "Rx checksumming"; tcp-segmentation-offload -> "TCP
    // segmentation offload".
    const QStringList upper { QStringLiteral("rx"), QStringLiteral("tx"), QStringLiteral("tcp"),
        QStringLiteral("udp"), QStringLiteral("ip"), QStringLiteral("ipv4"), QStringLiteral("ipv6"),
        QStringLiteral("vlan"), QStringLiteral("fcoe"), QStringLiteral("sctp"), QStringLiteral("gso"),
        QStringLiteral("gro"), QStringLiteral("lro"), QStringLiteral("tso"), QStringLiteral("sg"),
        QStringLiteral("ecn"), QStringLiteral("crc"), QStringLiteral("eee"), QStringLiteral("rxvlan") };
    QStringList words = key.split(u'-');
    for (QString& word : words) {
        if (word.isEmpty()) {
            continue;
        }
        if (upper.contains(word)) {
            word = word.toUpper();
        } else {
            word[0] = word[0].toUpper();
        }
    }
    return words.join(u' ');
}

} // namespace

Ethernet::Ethernet(QObject* parent)
    : QObject(parent)
{
}

void Ethernet::setDevice(const QString& device)
{
    if (device == m_device) {
        return;
    }
    m_device = device;
    emit changed();
    refresh();
}

void Ethernet::refresh()
{
    if (m_device.isEmpty()) {
        return;
    }
    read();
    emit changed();
}

void Ethernet::read()
{
    const QString device = m_device;

    // The link: speed, duplex, auto-negotiation and whether a cable is in.
    const QString settings = run(QStringLiteral("ethtool"), { device });
    QVariantList link;
    auto add = [&link](const QString& label, const QString& value) {
        if (value.isEmpty()) {
            return;
        }
        // ethtool answers in English: on/off, yes/no.
        QString shown = value;
        if (shown == QLatin1String("on")) {
            shown = tr("on");
        } else if (shown == QLatin1String("off")) {
            shown = tr("off");
        } else if (shown == QLatin1String("yes")) {
            shown = tr("yes");
        } else if (shown == QLatin1String("no")) {
            shown = tr("no");
        }
        link.append(QVariantMap{ { QStringLiteral("label"), label }, { QStringLiteral("value"), shown } });
    };
    add(tr("Speed"), field(settings, QStringLiteral("Speed")));
    add(tr("Duplex"), field(settings, QStringLiteral("Duplex")));
    add(tr("Auto-negotiation"), field(settings, QStringLiteral("Auto-negotiation")));
    add(tr("Link"), field(settings, QStringLiteral("Link detected")));
    add(tr("Driver"), field(settings, QStringLiteral("driver")));
    add(tr("Bus"), field(settings, QStringLiteral("bus-info")));
    m_link = link;

    // The offloads: only the ones without indentation, the meaningful set.
    QVariantList features;
    for (const QString& line : run(QStringLiteral("ethtool"), { QStringLiteral("-k"), device }).split(u'\n')) {
        if (line.isEmpty() || line.startsWith(u'\t') || line.contains(u':' ) == false) {
            continue;
        }
        const int colon = line.indexOf(u':');
        const QString name = line.left(colon).trimmed();
        bool fixed = false;
        const bool enabled = onOff(line.mid(colon + 1).trimmed(), &fixed);
        if (name.isEmpty() || name.startsWith(QLatin1String("Features"))) {
            continue; // ethtool's own header line
        }
        if (fixed) {
            continue; // the driver decides these; there is nothing to set
        }
        features.append(QVariantMap{
            { QStringLiteral("name"), name },
            { QStringLiteral("label"), readableName(name) },
            { QStringLiteral("enabled"), enabled },
            { QStringLiteral("fixed"), fixed },
        });
    }
    m_features = features;

    // The ring buffers.
    const QString rings = run(QStringLiteral("ethtool"), { QStringLiteral("-g"), device });
    const QString maximums = rings.section(QLatin1String("Pre-set maximums:"), 1).section(QLatin1String("Current hardware settings:"), 0, 0);
    const QString currentRings = rings.section(QLatin1String("Current hardware settings:"), 1);
    m_ringRx = field(currentRings, QStringLiteral("RX")).toInt();
    m_ringTx = field(currentRings, QStringLiteral("TX")).toInt();
    m_ringRxMax = field(maximums, QStringLiteral("RX")).toInt();
    m_ringTxMax = field(maximums, QStringLiteral("TX")).toInt();
    // The driver may answer "n/a" for the rows it does not use; the RX and TX
    // counts themselves tell whether there are ring buffers to set.
    m_ringSupported = m_ringRx > 0 && m_ringTx > 0;

    // Interrupt coalescing, where the driver has it.
    const QString coalesce = run(QStringLiteral("ethtool"), { QStringLiteral("-c"), device });
    m_coalesceSupported = !coalesce.isEmpty() && !coalesce.contains(QLatin1String("not supported"))
        && !coalesce.contains(QLatin1String("Operation not supported"));
    if (m_coalesceSupported) {
        m_coalesceRx = field(coalesce, QStringLiteral("rx-usecs")).toInt();
        m_coalesceTx = field(coalesce, QStringLiteral("tx-usecs")).toInt();
    }

    // Wake-on-LAN: what it supports, and whether it is on ("g" in the list).
    const QString supportsWake = field(settings, QStringLiteral("Supports Wake-on"));
    m_wolSupported = !supportsWake.isEmpty() && supportsWake != QLatin1String("d");
    const QString wake = field(settings, QStringLiteral("Wake-on"));
    m_wol = !wake.isEmpty() && wake != QLatin1String("d");

    // Energy-Efficient Ethernet.
    const QString eee = run(QStringLiteral("ethtool"), { QStringLiteral("--show-eee"), device });
    m_eeeSupported = eee.contains(QLatin1String("EEE status"));
    if (m_eeeSupported) {
        m_eee = field(eee, QStringLiteral("EEE status")).contains(QLatin1String("enabled"));
    }

    // The MTU, from the kernel itself.
    const QString linkLine = run(QStringLiteral("ip"), { QStringLiteral("-o"), QStringLiteral("link"), QStringLiteral("show"), device });
    const QRegularExpression mtuPattern(QStringLiteral("\\\\bmtu\\\\s+(\\\\d+)"));
    const QRegularExpressionMatch found = mtuPattern.match(linkLine);
    if (found.hasMatch()) {
        m_mtu = found.captured(1).toInt();
    }
}

void Ethernet::write(const QStringList& arguments, const QString& message)
{
    if (m_busy || m_device.isEmpty()) {
        return;
    }
    m_busy = true;
    emit changed();
    runPrivileged(this, arguments, [this, message](int code, const QString&) {
        m_busy = false;
        if (code == 0) {
            emit finished(message);
        } else {
            emit failed(tr("The setting could not be changed"));
        }
        refresh();
    });
}

void Ethernet::setFeature(const QString& name, bool on)
{
    write({ QStringLiteral("ethtool"), QStringLiteral("-K"), m_device, name, on ? QStringLiteral("on") : QStringLiteral("off") },
          tr("Offload changed"));
}

void Ethernet::setRing(int rx, int tx)
{
    write({ QStringLiteral("ethtool"), QStringLiteral("-G"), m_device,
              QStringLiteral("rx"), QString::number(qMax(16, rx)), QStringLiteral("tx"), QString::number(qMax(16, tx)) },
          tr("Ring buffers changed"));
}

void Ethernet::setCoalesce(int rxUsecs, int txUsecs)
{
    write({ QStringLiteral("ethtool"), QStringLiteral("-C"), m_device,
              QStringLiteral("rx-usecs"), QString::number(qMax(0, rxUsecs)), QStringLiteral("tx-usecs"), QString::number(qMax(0, txUsecs)) },
          tr("Interrupt coalescing changed"));
}

void Ethernet::setWol(bool on)
{
    write({ QStringLiteral("ethtool"), QStringLiteral("-s"), m_device, QStringLiteral("wol"), on ? QStringLiteral("g") : QStringLiteral("d") },
          on ? tr("Wake-on-LAN is on") : tr("Wake-on-LAN is off"));
}

void Ethernet::setEee(bool on)
{
    write({ QStringLiteral("ethtool"), QStringLiteral("--set-eee"), m_device, QStringLiteral("eee"), on ? QStringLiteral("on") : QStringLiteral("off") },
          on ? tr("Energy-Efficient Ethernet is on") : tr("Energy-Efficient Ethernet is off"));
}

void Ethernet::setMtu(int mtu)
{
    write({ QStringLiteral("ip"), QStringLiteral("link"), QStringLiteral("set"), QStringLiteral("dev"), m_device,
              QStringLiteral("mtu"), QString::number(qBound(576, mtu, 9000)) },
          tr("MTU changed"));
}
