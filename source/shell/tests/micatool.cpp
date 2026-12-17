// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

// A nested build must not silently launch older /usr/bin Mica applications.

#include "micatool.h"
#include "desktopexec.h"

#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QTemporaryDir>
#include <QTest>

class MicaToolTest : public QObject {
    Q_OBJECT

    QByteArray m_originalPath;
    bool m_hadPath = false;

    static void makeFile(const QString& path, bool executable = true)
    {
        QVERIFY(QDir().mkpath(QFileInfo(path).absolutePath()));
        QFile file(path);
        QVERIFY(file.open(QIODevice::WriteOnly));
        QVERIFY(file.write("#!/bin/sh\n") > 0);
        file.close();
        QFileDevice::Permissions permissions = QFileDevice::ReadOwner | QFileDevice::WriteOwner;
        if (executable)
            permissions |= QFileDevice::ExeOwner;
        QVERIFY(file.setPermissions(permissions));
    }

private slots:
    void init()
    {
        m_hadPath = qEnvironmentVariableIsSet("PATH");
        m_originalPath = qgetenv("PATH");
    }

    void cleanup()
    {
        if (m_hadPath)
            qputenv("PATH", m_originalPath);
        else
            qunsetenv("PATH");
    }

    void prefersBuildTree()
    {
        QTemporaryDir dir;
        QVERIFY(dir.isValid());
        const QString shell = dir.filePath("build/shell");
        const QString settings = dir.filePath("build/settings/mica-settings");
        const QString files = dir.filePath("build/explorer/mica-files");
        const QString installed = dir.filePath("installed");
        QVERIFY(QDir().mkpath(shell)); // ../settings requires shell/ to exist
        makeFile(settings);
        makeFile(files);
        makeFile(installed + "/mica-settings");
        makeFile(installed + "/mica-files");
        qputenv("PATH", QFile::encodeName(installed));

        QCOMPARE(mica::toolExecutable("mica-settings", "settings", shell, "mica-shell"),
            QFileInfo(settings).canonicalFilePath());
        QCOMPARE(mica::toolExecutable("mica-files", "explorer", shell, "mica-shell"),
            QFileInfo(files).canonicalFilePath());
    }

    void besideExecutableThenPath()
    {
        QTemporaryDir dir;
        QVERIFY(dir.isValid());
        const QString shell = dir.filePath("build/shell");
        const QString alongside = shell + "/mica-settings";
        const QString installed = dir.filePath("installed/mica-settings");
        makeFile(alongside);
        makeFile(installed);
        qputenv("PATH", QFile::encodeName(QFileInfo(installed).absolutePath()));

        QCOMPARE(mica::toolExecutable("mica-settings", "settings", shell, "mica-shell"),
            QFileInfo(alongside).canonicalFilePath());
        QVERIFY(QFile::remove(alongside));
        QCOMPARE(mica::toolExecutable("mica-settings", "settings", shell, "mica-shell"),
            QFileInfo(installed).canonicalFilePath());
        QVERIFY(QFile::remove(installed));
        QVERIFY(mica::toolExecutable("mica-settings", "settings", shell, "mica-shell").isEmpty());
    }

    void skipsNonExecutableBuildArtifacts()
    {
        QTemporaryDir dir;
        QVERIFY(dir.isValid());
        const QString shell = dir.filePath("build/shell");
        const QString local = dir.filePath("build/settings/mica-settings");
        const QString installed = dir.filePath("installed/mica-settings");
        QVERIFY(QDir().mkpath(shell));
        makeFile(local, false);
        makeFile(installed);
        qputenv("PATH", QFile::encodeName(QFileInfo(installed).absolutePath()));

        QCOMPARE(mica::toolExecutable("mica-settings", "settings", shell, "mica-shell"),
            QFileInfo(installed).canonicalFilePath());
    }

    void desktopFileLaunches()
    {
        QTemporaryDir dir;
        QVERIFY(dir.isValid());
        const QString shell = dir.filePath("build/shell");
        const QString files = dir.filePath("build/explorer/mica-files");
        const QString settings = dir.filePath("build/settings/mica-settings");
        const QString installedDir = dir.filePath("installed");
        const QString installedSettings = installedDir + QStringLiteral("/mica-settings");
        QVERIFY(QDir().mkpath(shell));
        makeFile(files);
        makeFile(settings);
        makeFile(installedDir + QStringLiteral("/mica-files"));
        makeFile(installedSettings);
        qputenv("PATH", QFile::encodeName(installedDir));

        // The same .desktop Exec parsing/expansion used by AppModel::launchEntry.
        const auto command = [&shell](const QString& exec, const QList<QUrl>& urls) {
            const auto parsed = DesktopExec::split(exec);
            QStringList args = DesktopExec::expand(parsed.arguments, urls, {});
            args[0] = mica::desktopExecutable(args.first(), shell);
            return args;
        };
        const QUrl url = QUrl::fromLocalFile(QStringLiteral("/tmp/file with space"));
        QCOMPARE(command(QStringLiteral("mica-files %U"), { url }),
            (QStringList { QFileInfo(files).canonicalFilePath(), url.toString(QUrl::FullyEncoded) }));
        QCOMPARE(command(QStringLiteral("mica-settings --page sound"), {}),
            (QStringList { QFileInfo(settings).canonicalFilePath(), QStringLiteral("--page"), QStringLiteral("sound") }));

        // Other applications, explicitly chosen paths, and field codes are untouched.
        QCOMPARE(command(QStringLiteral("other-app %f"), { url }),
            (QStringList { QStringLiteral("other-app"), url.toLocalFile() }));
        QCOMPARE(mica::desktopExecutable(QStringLiteral("/usr/bin/mica-files"), shell),
            QStringLiteral("/usr/bin/mica-files"));
        QCOMPARE(mica::desktopExecutable(QStringLiteral("mica-files-wrapper"), shell),
            QStringLiteral("mica-files-wrapper"));

        // Desktop actions can intentionally open a second instance of Files.
        QCOMPARE(mica::desktopExecutable(QStringLiteral("mica-files"), dir.filePath("build/explorer")),
            QFileInfo(files).canonicalFilePath());

        // Falling back to the installed program preserves existing launches.
        QVERIFY(QFile::remove(settings));
        QCOMPARE(mica::desktopExecutable(QStringLiteral("mica-settings"), shell),
            QFileInfo(installedSettings).canonicalFilePath());
        QVERIFY(QFile::remove(installedSettings));
        QCOMPARE(mica::desktopExecutable(QStringLiteral("mica-settings"), shell),
            QStringLiteral("mica-settings"));
    }

    void neverLaunchSelf()
    {
        QTemporaryDir dir;
        QVERIFY(dir.isValid());
        const QString shell = dir.filePath("build/shell");
        QVERIFY(QDir().mkpath(shell));
        makeFile(dir.filePath("build/settings/mica-settings"));
        makeFile(dir.filePath("installed/mica-settings"));
        qputenv("PATH", QFile::encodeName(dir.filePath("installed")));

        QVERIFY(mica::toolExecutable("mica-settings", "settings", shell, "mica-settings").isEmpty());
    }
};

QTEST_GUILESS_MAIN(MicaToolTest)
#include "micatool.moc"
