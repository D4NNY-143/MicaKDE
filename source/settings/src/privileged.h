// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#pragma once

#include <QObject>
#include <QProcess>
#include <QString>
#include <QStringList>

#include <functional>

// Runs `argv` as root, without asking when that is possible: Mica's machines
// have passwordless sudo (sudo -n), so the firewall, AdGuard and ClamAV are
// changed straight away. Where sudo asks, pkexec takes over and polkit draws
// the password, which Mica's own agent answers.
inline void runPrivileged(QObject* owner, const QStringList& arguments, std::function<void(int, const QString&)> done)
{
    auto* probe = new QProcess(owner);
    QObject::connect(probe, QOverload<int, QProcess::ExitStatus>::of(&QProcess::finished), owner,
        [owner, probe, arguments, done](int code, QProcess::ExitStatus) {
            probe->deleteLater();
            const bool passwordless = code == 0; // "sudo -n true" went through
            auto* run = new QProcess(owner);
            QObject::connect(run, QOverload<int, QProcess::ExitStatus>::of(&QProcess::finished), owner,
                [run, done](int result, QProcess::ExitStatus) {
                    const QString output = QString::fromUtf8(run->readAllStandardOutput() + run->readAllStandardError());
                    run->deleteLater();
                    done(result, output);
                });
            if (passwordless) {
                run->start(QStringLiteral("sudo"), QStringList { QStringLiteral("-n") } + arguments);
            } else {
                run->start(QStringLiteral("pkexec"), arguments);
            }
        });
    probe->start(QStringLiteral("sudo"), { QStringLiteral("-n"), QStringLiteral("true") });
}
