// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#pragma once

#include <QCoreApplication>
#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusPendingCall>
#include <QJsonDocument>
#include <QJsonObject>
#include <QLocalSocket>
#include <QStandardPaths>
#include <QStringList>
#include <QVariantMap>

namespace mica::files {

// The shell forwards file operations to mica-files. A dedicated Explorer
// window owns the FileOps worker, conflict prompts, progress and cancellation.
// Neither clipboard paste nor desktop drops may launch cp/mv behind its back.
enum class TransferAction : int { Automatic = 0, Copy = 1, Move = 2 };

struct TransferRequest {
    TransferAction action = TransferAction::Automatic;
    QString directory;
    QStringList sources;
};

// Positional paths follow "--" so filenames beginning with '-' remain safe.
// Keep encoding and decoding here, shared by the shell and Explorer.
inline QStringList transferArguments(TransferAction action, const QString& directory, const QStringList& sources)
{
    const QString mode = action == TransferAction::Copy ? QStringLiteral("copy")
        : action == TransferAction::Move ? QStringLiteral("move") : QStringLiteral("auto");
    QStringList arguments { QStringLiteral("--mica-transfer"), mode, directory, QStringLiteral("--") };
    arguments.append(sources);
    return arguments;
}

inline bool parseTransferArguments(const QStringList& args, TransferRequest* out)
{
    if (!out || args.size() < 5 || args.at(0) != QLatin1String("--mica-transfer")
        || args.at(3) != QLatin1String("--") || args.at(2).isEmpty()) {
        return false;
    }
    TransferAction action;
    if (args.at(1) == QLatin1String("copy")) {
        action = TransferAction::Copy;
    } else if (args.at(1) == QLatin1String("move")) {
        action = TransferAction::Move;
    } else if (args.at(1) == QLatin1String("auto")) {
        action = TransferAction::Automatic;
    } else {
        return false;
    }
    if (args.mid(4).contains(QString())) {
        return false;
    }
    *out = { action, args.at(2), args.mid(4) };
    return true;
}

// Explorer acknowledges startup only after the QML transfer window exists.
// Without this acknowledgement, a successful startDetached() would hide a
// failed dynamic loader or an early process crash from the desktop.
inline void acknowledgeTransferStartup()
{
    const QString runtime = QStandardPaths::writableLocation(QStandardPaths::RuntimeLocation);
    const QString display = qEnvironmentVariable("WAYLAND_DISPLAY", QStringLiteral("wayland-0"));
    QLocalSocket socket;
    socket.connectToServer(runtime + QStringLiteral("/mica-shell-") + display + QStringLiteral(".sock"));
    if (socket.waitForConnected(300)) {
        socket.write("desktop-transfer-ready " + QByteArray::number(QCoreApplication::applicationPid()) + '\n');
        socket.waitForBytesWritten(300);
    }
}

// Both the shell (spawn failed) and Explorer (invalid startup request) use a
// visible desktop notification, rather than relying on journal-only errors.
// A transfer that could not start at all (the sources are gone, the
// destination is not there): the shell's file-operation window shows it as a
// failed action — the same window as a transfer in progress, never a
// notification. The shell is the one window that can say so; without it (a
// bare install) the reason is lost with the process.
inline void notifyTransferStartupFailure(const QString& detail)
{
    const QString runtimeDir = QStandardPaths::writableLocation(QStandardPaths::RuntimeLocation);
    const QString display = qEnvironmentVariable("WAYLAND_DISPLAY", QStringLiteral("wayland-0"));
    QLocalSocket socket;
    socket.connectToServer(runtimeDir + QStringLiteral("/mica-shell-") + display + QStringLiteral(".sock"));
    if (!socket.waitForConnected(500)) {
        return;
    }
    // Only what happened, in the sender's language: the heading is the
    // shell's to say (it is the one showing it).
    const QJsonObject request { { QStringLiteral("message"), detail } };
    socket.write("file-error " + QJsonDocument(request).toJson(QJsonDocument::Compact) + '\n');
    socket.waitForBytesWritten(500);
}

} // namespace mica::files
