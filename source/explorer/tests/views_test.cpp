// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

// File Explorer's views under Qt Quick Test (tst_*.qml next to this one), on
// a real FolderModel over a folder of files made here: a recycled row or cell
// takes its new file's state at once (docs/visual-coherence.md §6.8). A
// private mica.conf sets the durations three times Mica's, so a fade still
// running would be caught. Long transfers' progress is the shell's window
// (FileOperations.qml), not a panel of this process: nothing to fake here.

#include "controls.h"
#include "foldermodel.h"
#include "iconprovider.h"

#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QImage>
#include <QPainter>
#include <QPdfWriter>
#include <QQmlContext>
#include <QQmlEngine>
#include <QTemporaryDir>
#include <QtQml/qqmlextensionplugin.h>
#include <QtQuickTest/quicktest.h>

Q_IMPORT_QML_PLUGIN(Mica_ControlsPlugin)

namespace {
QString folder;
QString image; // for the quick preview
QString pdf; // three pages, empty without QtPdf
}

// What the quick preview asks for: the answer at once, a PDF or else an
// image. The transfer jobs' progress is the shell's own window now
// (FileOperations.qml), so this stands in for nothing else.
class TestPeekOps : public QObject {
    Q_OBJECT
public:
    Q_INVOKABLE void peek(const QString& path)
    {
        const bool isPdf = path.endsWith(QLatin1String(".pdf"));
        emit peekReady(path, QVariantMap { { QStringLiteral("kind"), isPdf ? QStringLiteral("pdf") : QStringLiteral("image") },
                                 { QStringLiteral("name"), QFileInfo(path).fileName() } });
    }
signals:
    void peekReady(const QString& path, const QVariantMap& result);
};

class Setup : public QObject {
    Q_OBJECT

public slots:
    void qmlEngineAvailable(QQmlEngine* engine)
    {
        mica::controls::install(*engine, Appearance::Mode::Apps);
        engine->addImageProvider(QStringLiteral("fileicon"), new IconProvider(32));
        engine->rootContext()->setContextProperty(QStringLiteral("TestFolder"), folder);
        engine->rootContext()->setContextProperty(QStringLiteral("TestImage"), image);
        engine->rootContext()->setContextProperty(QStringLiteral("TestPdf"), pdf);
        engine->rootContext()->setContextProperty(QStringLiteral("Ops"), &m_ops);
    }
private:
    TestPeekOps m_ops;
};

int main(int argc, char** argv)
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
    conf.close();

    // 300 files, sorted by name: file-000 … file-299.
    folder = home.filePath(QStringLiteral("files"));
    QDir().mkpath(folder);
    for (int i = 0; i < 300; ++i) {
        QFile file(QStringLiteral("%1/file-%2.txt").arg(folder).arg(i, 3, 10, QLatin1Char('0')));
        if (!file.open(QIODevice::WriteOnly)) {
            return 1;
        }
    }

    // Outside the folder: the views count its 300 files.
    image = home.filePath(QStringLiteral("peek.png"));
    QImage picture(400, 300, QImage::Format_RGB32);
    picture.fill(Qt::darkCyan);
    if (!picture.save(image)) {
        return 1;
    }
#ifdef MICA_FILES_PDF
    pdf = home.filePath(QStringLiteral("peek.pdf"));
    {
        QPdfWriter writer(pdf);
        QPainter painter(&writer);
        for (int i = 1; i < 3; ++i) {
            writer.newPage();
        }
    }
#endif

    qmlRegisterType<FolderModel>("Mica.Files.Backend", 1, 0, "FolderModel");
    Setup setup;
    return quick_test_main_with_setup(argc, argv, "files-views", QUICK_TEST_SOURCE_DIR, &setup);
}

#include "views_test.moc"
