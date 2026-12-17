// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

// mica-files: Mica's File Explorer, like Windows 11's.
//
//   mica-files [folder or file...]   (a file: its folder opens, with the file selected)
//   mica-files --pick-folder [where]  a folder for another app: the answer
//   mica-files --pick-file [where]    goes to standard output, one line
//   mica-files --pick-save [where] [--name suggested]   a name to write
//
// Goal: a cold start under 150 ms (README, "Measurable goals"). That's why
// there are no Qt Quick Controls, and what the first frame doesn't need (apps
// for "Open with", service menus) is prepared afterwards. With
// MICA_FILES_TIMING=1 it prints how long it took.

#include "appmodel.h"
#include "../../common/filetransferrequest.h"
#include "controls.h"
#include "fileops.h"
#include "language.h"
#include "filethumbnails.h"
#include "foldermodel.h"
#include "iconprovider.h"
#include "picker.h"
#include "places.h"
#include "servicemenus.h"
#include "systemactions.h"

#include <QDir>
#include <QElapsedTimer>
#include <QFile>
#include <QFileInfo>
#include <QGuiApplication>
#include <QIcon>
#include <QQmlApplicationEngine>
#include <QQmlContext>
#include <QQuickWindow>
#include <QTimer>
#include <QUrl>
#include <QtQml/QQmlExtensionPlugin>

#include <ctime>
#include <unistd.h>

Q_IMPORT_QML_PLUGIN(Mica_ControlsPlugin)

namespace {

// How long since the process started (ms), from /proc/self/stat.
double sinceProcessStart()
{
    QFile stat(QStringLiteral("/proc/self/stat"));
    if (!stat.open(QIODevice::ReadOnly)) {
        return -1;
    }
    const QByteArray line = stat.readAll();
    const QList<QByteArray> fields = line.mid(line.lastIndexOf(')') + 2).split(' ');
    if (fields.size() < 20) {
        return -1;
    }
    const double startTicks = fields.at(19).toDouble(); // field 22 of stat
    timespec now {};
    clock_gettime(CLOCK_BOOTTIME, &now);
    const double ticks = double(sysconf(_SC_CLK_TCK));
    return (now.tv_sec + now.tv_nsec / 1e9 - startTicks / ticks) * 1000.0;
}

} // namespace

int main(int argc, char* argv[])
{
    QElapsedTimer sinceMain;
    sinceMain.start();
    const bool timing = qEnvironmentVariableIntValue("MICA_FILES_TIMING") > 0;

    // Text with FreeType and font hinting, like Plasma and Windows: crisper
    // than Qt Quick's default text (distance fields, no hinting), on the
    // output's real pixels even at fractional scales.
    if (qEnvironmentVariableIsEmpty("QT_QUICK_DEFAULT_TEXT_RENDER_TYPE")) {
        QQuickWindow::setTextRenderType(QQuickWindow::NativeTextRendering);
    }
    // What this starts (a file with its default application) inherits this
    // process's environment: GTK apps then use the portal for their file
    // dialogs, which session/mica-portals.conf sends to Mica's picker.
    qputenv("GTK_USE_PORTAL", "1");

    QGuiApplication app(argc, argv);
    QGuiApplication::setApplicationName(QStringLiteral("mica-files"));
    QQmlApplicationEngine* qmlEngine = nullptr;
    mica::language::install(QStringLiteral("mica-files"), [&qmlEngine] {
        // No application display name: Qt would append it to every window
        // title ("Downloads — Datei-Manager"), and Windows names the folder
        // there, nothing else. The application's name for the taskbar, the
        // window list and the menus comes from the desktop entry.
        QGuiApplication::setApplicationDisplayName(QString());
        if (qmlEngine) {
            qmlEngine->retranslate();
        }
    });
    QGuiApplication::setApplicationDisplayName(QString());
    QGuiApplication::setOrganizationName(QStringLiteral("Mica"));
    QGuiApplication::setDesktopFileName(QStringLiteral("mica-files"));
    QGuiApplication::setWindowIcon(QIcon::fromTheme(QStringLiteral("system-file-manager")));

    QIcon::setFallbackThemeName(QStringLiteral("hicolor"));

    // Where to open: the given folder, or the given file's folder (selected).
    // This PC, like the reference window: folders and drives, no Home page.
    QString start = QStringLiteral("thispc:");
    QString select;
    // "mica-files --pick-folder [where]" / "--pick-file [where]": the window
    // is a picker for another app (Picker).
    QString pickMode;
    const QStringList args = app.arguments().mid(1);
    mica::files::TransferRequest externalTransfer;
    const bool transferMode = mica::files::parseTransferArguments(args, &externalTransfer);
    if (!args.isEmpty() && args.first() == QLatin1String("--mica-transfer") && !transferMode) {
        qCritical("mica-files: invalid transfer request");
        mica::files::notifyTransferStartupFailure(
            QCoreApplication::translate("Files", "Invalid transfer request."));
        return 2;
    }
    if (transferMode && !QFileInfo(externalTransfer.directory).isDir()) {
        qCritical("mica-files: destination folder does not exist");
        mica::files::notifyTransferStartupFailure(
            QCoreApplication::translate("Files", "The destination folder does not exist."));
        return 2;
    }
    QString pickTitle;
    QString pickLabel;
    QString pickName;
    if (transferMode) {
        start = QFileInfo(externalTransfer.directory).absoluteFilePath();
    } else if (!args.isEmpty() && args.first().startsWith(QLatin1String("--pick-"))) {
        if (args.first() == QLatin1String("--pick-folder")) {
            pickMode = QStringLiteral("folder");
        } else if (args.first() == QLatin1String("--pick-file")) {
            pickMode = QStringLiteral("file");
        } else if (args.first() == QLatin1String("--pick-save")) {
            pickMode = QStringLiteral("save");
        } else {
            qCritical("mica-files: unknown picker mode");
            return 2;
        }
        // [where] then the caller's own words: --title, --label, --name.
        for (int i = 1; i < args.size(); ++i) {
            const QString& arg = args.at(i);
            if (arg == QLatin1String("--title") && i + 1 < args.size()) {
                pickTitle = args.at(++i);
                continue;
            }
            if (arg == QLatin1String("--label") && i + 1 < args.size()) {
                pickLabel = args.at(++i);
                continue;
            }
            if (arg == QLatin1String("--name") && i + 1 < args.size()) {
                pickName = args.at(++i);
                continue;
            }
            const QUrl url = QUrl::fromUserInput(arg, QDir::currentPath(), QUrl::AssumeLocalFile);
            const QFileInfo info(url.isLocalFile() ? url.toLocalFile() : arg);
            if (info.isDir()) {
                start = info.absoluteFilePath();
            }
        }
    } else if (!args.isEmpty()) {
        const QUrl url = QUrl::fromUserInput(args.first(), QDir::currentPath(), QUrl::AssumeLocalFile);
        const QFileInfo info(url.isLocalFile() ? url.toLocalFile() : args.first());
        if (info.isDir()) {
            start = info.absoluteFilePath();
        } else if (info.exists()) {
            start = info.absolutePath();
            select = info.absoluteFilePath();
        }
    }

    qmlRegisterType<FolderModel>("Mica.Files.Backend", 1, 0, "FolderModel");

    AppModel apps;
    FileOps ops(&apps);
    Places places;
    places.setTransferGuard([&ops](const QString& device) { return ops.activeOnDevice(device); });
    ops.setEjectGuard([&places](const QStringList& sources, const QString& destination) {
        for (const QString& device : places.ejectingDevices()) {
            if (FileOps::pathsOnDevice(sources, destination, device)) {
                return true;
            }
        }
        return false;
    });
    SystemActions system;
    ServiceMenus serviceMenus;
    Picker picker(pickMode, pickTitle, pickLabel, pickName);

    QQmlApplicationEngine engine;
    qmlEngine = &engine;
    // Theme and Style (the apps' mode, the accent and Mica from the shell;
    // icons from the matching theme, breeze or breeze-dark): Mica.Controls.
    Appearance* style = mica::controls::install(engine, Appearance::Mode::Apps);
    engine.addImageProvider(QStringLiteral("fileicon"), new IconProvider(32));
    engine.addImageProvider(QStringLiteral("filethumb"), new FileThumbnailProvider);
    QQmlContext* context = engine.rootContext();
    context->setContextProperty(QStringLiteral("Apps"), &apps);
    context->setContextProperty(QStringLiteral("Ops"), &ops);
    context->setContextProperty(QStringLiteral("Places"), &places);
    context->setContextProperty(QStringLiteral("System"), &system);
    context->setContextProperty(QStringLiteral("ServiceMenus"), &serviceMenus);
    context->setContextProperty(QStringLiteral("Pick"), &picker);
    context->setContextProperty(QStringLiteral("StartLocation"), start);
    context->setContextProperty(QStringLiteral("StartSelection"), select);
    engine.loadFromModule("Mica.Files", "Main");
    if (engine.rootObjects().isEmpty()) {
        if (transferMode) {
            mica::files::notifyTransferStartupFailure(
                QCoreApplication::translate("Files", "Could not open the file transfer window."));
        }
        return 1;
    }
    // A desktop paste/drop uses exactly the same FileOps requestTransfer()
    // pipeline as Explorer's own paste/drop: conflict UI, progress and cancel.
    // Dispatch only after the QML window has connected to Ops signals.
    if (transferMode) {
        QStringList urls;
        for (const QString& source : externalTransfer.sources) {
            const QFileInfo info(source);
            if (info.exists()) {
                urls.append(QUrl::fromLocalFile(info.absoluteFilePath()).toString());
            }
        }
        if (urls.isEmpty()) {
            qCritical("mica-files: no valid source files for transfer");
            mica::files::notifyTransferStartupFailure(
                QCoreApplication::translate("Files", "The source files are no longer available."));
            return 2;
        }
        QTimer::singleShot(0, &ops, [&ops, urls, externalTransfer] {
            ops.dropFromDesktop(urls, externalTransfer.directory, static_cast<int>(externalTransfer.action));
            mica::files::acknowledgeTransferStartup();
        });
    }

    auto* window = qobject_cast<QQuickWindow*>(engine.rootObjects().first());
    if (window) {
        QObject::connect(window, &QQuickWindow::frameSwapped, &app, [&, timing] {
            static bool first = true;
            if (!first) {
                return;
            }
            first = false;
            if (timing) {
                std::fprintf(stderr, "mica-files: first frame %.0f ms after main, %.0f ms after process start\n",
                    double(sinceMain.nsecsElapsed()) / 1e6, sinceProcessStart());
            }
            // What the first frame doesn't need.
            QTimer::singleShot(0, &app, [&apps, style] {
                apps.reload();
                style->watch();
            });
        }, Qt::QueuedConnection);
    }
    return app.exec();
}

