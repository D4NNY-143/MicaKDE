// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#pragma once

// What Mica's Qt Quick Test runners (the controls', the shell's, Settings')
// share: a private home, offscreen with Qt Quick's software renderer (no
// GPU in CI), and a mica.conf with durations three times Mica's, so a fade
// can be caught halfway; with MICA_TEST_ANIMATION_EFFECTS=no animation
// effects are off (two ctest entries per runner).

#include <QDir>
#include <QFile>
#include <QTemporaryDir>
#include <QtQuickTest/quicktest.h>

namespace mica::test {

inline int quickTestMain(int argc, char** argv, const char* name, const char* sourceDir, QObject* setup)
{
    QTemporaryDir home;
    qputenv("XDG_CONFIG_HOME", home.filePath(QStringLiteral("config")).toUtf8());
    qputenv("XDG_CACHE_HOME", home.filePath(QStringLiteral("cache")).toUtf8());
    qputenv("QT_QPA_PLATFORM", "offscreen");
    if (qEnvironmentVariableIsEmpty("QT_QUICK_BACKEND")) {
        qputenv("QT_QUICK_BACKEND", "software");
    }
    QDir().mkpath(home.filePath(QStringLiteral("config/mica")));
    QFile conf(home.filePath(QStringLiteral("config/mica/mica.conf")));
    if (!conf.open(QIODevice::WriteOnly)) {
        return 1;
    }
    conf.write("animation-duration=300\n");
    if (qEnvironmentVariable("MICA_TEST_ANIMATION_EFFECTS") == QLatin1String("no")) {
        conf.write("animation-effects=no\n");
    }
    conf.close();
    return quick_test_main_with_setup(argc, argv, name, sourceDir, setup);
}

} // namespace mica::test
