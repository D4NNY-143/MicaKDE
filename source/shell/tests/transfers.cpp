// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#include "transfermonitor.h"

#include <QAbstractItemModel>
#include <QCoreApplication>
#include <QDBusConnection>
#include <QDBusMessage>
#include <QtTest>

class TransferEndpoint : public QObject {
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface", "org.mica.Files.Transfers")
public:
    int cancelledId = -1;
    int pausedId = -1;
    bool resumed = false;
public Q_SLOTS:
    Q_SCRIPTABLE void Cancel(int id) { cancelledId = id; }
    Q_SCRIPTABLE void Pause(int id) { pausedId = id; }
    Q_SCRIPTABLE void Resume(int id) { pausedId = id; resumed = true; }
};

class Transfers : public QObject {
    Q_OBJECT
private slots:
    void progressesAndFinishes()
    {
        TransferMonitor monitor;
        monitor.onChanged(QStringLiteral(":1.21"), 7, QStringLiteral("Copying videos"),
            10, 100, QStringLiteral("clip.mkv"), false, {});
        QCOMPARE(monitor.activeCount(), 1);
        QCOMPARE(monitor.jobs().size(), 1);
        QCOMPARE(monitor.jobs().first().toMap().value(QStringLiteral("done")).toInt(), 10);

        monitor.onChanged(QStringLiteral(":1.21"), 7, QStringLiteral("Copying videos"),
            80, 100, QStringLiteral("clip.mkv"), false, {});
        QCOMPARE(monitor.activeCount(), 1);
        QCOMPARE(monitor.jobs().first().toMap().value(QStringLiteral("done")).toInt(), 80);

        monitor.onChanged(QStringLiteral(":1.21"), 7, QStringLiteral("Copying videos"),
            100, 100, {}, true, {});
        QCOMPARE(monitor.activeCount(), 0);
        QVERIFY(monitor.jobs().first().toMap().value(QStringLiteral("finished")).toBool());
        // A snapshot of the same job (a shell restarted while it was running)
        // is the same card, not a second one.
        monitor.onSnapshot(QStringLiteral(":1.21"), 7, QStringLiteral("Copying videos"),
            100, 100, {}, true, {});
        QCOMPARE(monitor.jobs().size(), 1);
        monitor.onRemoved(QStringLiteral(":1.21"), 7);
        QVERIFY(monitor.jobs().isEmpty());
    }

    void detailCarriesTheFoldersAndPause()
    {
        TransferMonitor monitor;
        monitor.onChanged(QStringLiteral(":1.21"), 7, QStringLiteral("Copying videos"),
            10, 100, QStringLiteral("clip.mkv"), false, {});
        monitor.onDetail(QStringLiteral(":1.21"), 7, QStringLiteral("/home/user/models"),
            QStringLiteral("/mnt/hdd/models"), 5, false, false);
        const QVariantMap job = monitor.jobs().first().toMap();
        QCOMPARE(job.value(QStringLiteral("source")).toString(), QStringLiteral("/home/user/models"));
        QCOMPARE(job.value(QStringLiteral("destination")).toString(), QStringLiteral("/mnt/hdd/models"));
        QCOMPARE(job.value(QStringLiteral("count")).toInt(), 5);
        QCOMPARE(job.value(QStringLiteral("move")).toBool(), false);
        QCOMPARE(job.value(QStringLiteral("paused")).toBool(), false);

        // Pausing shows at once, before the process confirms it.
        monitor.pause(QStringLiteral(":1.21"), 7);
        QVERIFY(monitor.jobs().first().toMap().value(QStringLiteral("paused")).toBool());
        monitor.resume(QStringLiteral(":1.21"), 7);
        QVERIFY(!monitor.jobs().first().toMap().value(QStringLiteral("paused")).toBool());
        // A finished job cannot be paused.
        monitor.onChanged(QStringLiteral(":1.21"), 7, QStringLiteral("Copying videos"),
            100, 100, {}, true, {});
        monitor.pause(QStringLiteral(":1.21"), 7);
        QVERIFY(!monitor.jobs().first().toMap().value(QStringLiteral("paused")).toBool());
    }

    void reportedFailureIsShownAndDismissedLocally()
    {
        TransferMonitor monitor;
        monitor.report(QStringLiteral("File transfer did not start"),
            QStringLiteral("The destination folder does not exist."));
        QCOMPARE(monitor.jobs().size(), 1);
        QCOMPARE(monitor.activeCount(), 0);
        const QVariantMap job = monitor.jobs().first().toMap();
        QVERIFY(job.value(QStringLiteral("finished")).toBool());
        QCOMPARE(job.value(QStringLiteral("title")).toString(),
            QStringLiteral("File transfer did not start"));
        QCOMPARE(job.value(QStringLiteral("owner")).toString(), QString());
        // Nothing to ask over D-Bus: it goes.
        monitor.dismiss(job.value(QStringLiteral("owner")).toString(),
            job.value(QStringLiteral("id")).toInt());
        QVERIFY(monitor.jobs().isEmpty());
    }

    void oldCompletedJobsDoNotBlockNewOnes()
    {
        TransferMonitor monitor;
        for (int i = 1; i <= 128; ++i) {
            monitor.onSnapshot(QStringLiteral(":1.20"), i, QStringLiteral("Past copy"),
                100, 100, {}, true, QStringLiteral("Failed"));
        }
        QCOMPARE(monitor.jobs().size(), 128);
        monitor.onChanged(QStringLiteral(":1.21"), 1000, QStringLiteral("New copy"),
            1, 100, {}, false, {});
        QCOMPARE(monitor.jobs().size(), 128);
        QCOMPARE(monitor.activeCount(), 1);
    }

    void distinctExplorerProcesses()
    {
        TransferMonitor monitor;
        monitor.onChanged(QStringLiteral(":1.30"), 1, QStringLiteral("Copying A"),
            1, 10, {}, false, {});
        monitor.onChanged(QStringLiteral(":1.31"), 1, QStringLiteral("Copying B"),
            2, 10, {}, false, {});
        QCOMPARE(monitor.activeCount(), 2);

        monitor.onRemoved(QStringLiteral(":1.30"), 1);
        QCOMPARE(monitor.activeCount(), 1);
        QCOMPARE(monitor.jobs().first().toMap().value(QStringLiteral("owner")).toString(),
            QStringLiteral(":1.31"));
    }

    // A closed Explorer leaves no stale "copying" indicator, and what it was
    // doing stays visible as a failed action — in the file-operation window,
    // never as a notification.
    void deadExplorerLeavesAVisibleFailure()
    {
        TransferMonitor monitor;
        monitor.onChanged(QStringLiteral(":1.40"), 3, QStringLiteral("Copying"),
            2, 10, {}, false, {});
        monitor.onChanged(QStringLiteral(":1.40"), 4, QStringLiteral("Old copy"),
            10, 10, {}, true, {});
        monitor.onOwnerChanged(QStringLiteral(":1.40"), QStringLiteral(":1.40"), {});

        QCOMPARE(monitor.activeCount(), 0);
        QCOMPARE(monitor.jobs().size(), 1); // its finished card went with it
        const QVariantMap job = monitor.jobs().first().toMap();
        QVERIFY(job.value(QStringLiteral("finished")).toBool());
        QVERIFY(!job.value(QStringLiteral("error")).toString().isEmpty());
        QCOMPARE(job.value(QStringLiteral("owner")).toString(), QString());
        monitor.dismiss(QString(), job.value(QStringLiteral("id")).toInt());
        QVERIFY(monitor.jobs().isEmpty());
    }

    void receivesRealSessionBusSignal()
    {
        QDBusConnection bus = QDBusConnection::sessionBus();
        if (!bus.isConnected()) QSKIP("Session D-Bus unavailable");
        // Test process stands in for the installed Explorer executable.
        TransferMonitor monitor(nullptr, QCoreApplication::applicationFilePath());
        QDBusMessage message = QDBusMessage::createSignal(QStringLiteral("/org/mica/Files/Transfers"),
            QStringLiteral("org.mica.Files.Transfers"), QStringLiteral("Changed"));
        message << bus.baseService() << 42 << QStringLiteral("Copying")
                << qlonglong(1) << qlonglong(100) << QStringLiteral("clip.mkv") << false << QString();
        QVERIFY(bus.send(message));
        QTRY_COMPARE(monitor.activeCount(), 1);
        QCOMPARE(monitor.jobs().first().toMap().value(QStringLiteral("owner")).toString(), bus.baseService());

        // A malicious session-bus client cannot claim somebody else's owner,
        // even on the proper interface and object path.
        QDBusMessage forged = QDBusMessage::createSignal(QStringLiteral("/org/mica/Files/Transfers"),
            QStringLiteral("org.mica.Files.Transfers"), QStringLiteral("Changed"));
        forged << QStringLiteral(":1.999999") << 42 << QStringLiteral("Forged")
               << qlonglong(99) << qlonglong(100) << QString() << false << QString();
        QVERIFY(bus.send(forged));
        QTest::qWait(100);
        QCOMPARE(monitor.jobs().size(), 1);
        QCOMPARE(monitor.jobs().first().toMap().value(QStringLiteral("done")).toInt(), 1);

        QDBusMessage forgedRemoval = QDBusMessage::createSignal(QStringLiteral("/org/mica/Files/Transfers"),
            QStringLiteral("org.mica.Files.Transfers"), QStringLiteral("Removed"));
        forgedRemoval << QStringLiteral(":1.999999") << 42;
        QVERIFY(bus.send(forgedRemoval));
        QTest::qWait(100);
        QCOMPARE(monitor.activeCount(), 1);

        // A client whose actual executable is not mica-files is rejected,
        // even when its payload contains the correct unique bus name.
        TransferMonitor untrusted(nullptr, QStringLiteral("/nonexistent/mica-files"));
        QVERIFY(bus.send(message));
        QTest::qWait(100);
        QCOMPARE(untrusted.activeCount(), 0);
    }

    void remoteCancellationReachesExplorerEndpoint()
    {
        QDBusConnection bus = QDBusConnection::sessionBus();
        if (!bus.isConnected()) QSKIP("Session D-Bus unavailable");
        TransferEndpoint endpoint;
        const QString path = QStringLiteral("/org/mica/Files/Transfers");
        QVERIFY(bus.registerObject(path, &endpoint, QDBusConnection::ExportScriptableSlots));
        TransferMonitor monitor;
        monitor.onChanged(bus.baseService(), 93, QStringLiteral("Copying"),
            1, 100, {}, false, {});
        monitor.cancel(bus.baseService(), 93);
        QTRY_COMPARE(endpoint.cancelledId, 93);
        bus.unregisterObject(path);
    }

    // Pause and resume travel the same way as a cancellation.
    void pauseAndResumeReachExplorerEndpoint()
    {
        QDBusConnection bus = QDBusConnection::sessionBus();
        if (!bus.isConnected()) QSKIP("Session D-Bus unavailable");
        TransferEndpoint endpoint;
        const QString path = QStringLiteral("/org/mica/Files/Transfers");
        QVERIFY(bus.registerObject(path, &endpoint, QDBusConnection::ExportScriptableSlots));
        TransferMonitor monitor;
        monitor.onChanged(bus.baseService(), 95, QStringLiteral("Copying"),
            1, 100, {}, false, {});
        monitor.pause(bus.baseService(), 95);
        QTRY_COMPARE(endpoint.pausedId, 95);
        monitor.resume(bus.baseService(), 95);
        QTRY_VERIFY(endpoint.resumed);
        bus.unregisterObject(path);
    }

    void snapshotArrivesAsAFinishedCard()
    {
        QDBusConnection bus = QDBusConnection::sessionBus();
        if (!bus.isConnected()) QSKIP("Session D-Bus unavailable");
        TransferMonitor monitor(nullptr, QCoreApplication::applicationFilePath());
        QDBusMessage message = QDBusMessage::createSignal(QStringLiteral("/org/mica/Files/Transfers"),
            QStringLiteral("org.mica.Files.Transfers"), QStringLiteral("Snapshot"));
        message << bus.baseService() << 94 << QStringLiteral("Old copy")
                << qlonglong(100) << qlonglong(100) << QString() << true << QString();
        QVERIFY(bus.send(message));
        QTRY_COMPARE(monitor.jobs().size(), 1);
        QVERIFY(monitor.jobs().first().toMap().value(QStringLiteral("finished")).toBool());
    }

    // The window's rows come from the item model, which changes one row at a
    // time: a delegate (and its graph) survives a progress sample.
    void theModelKeepsOneRowPerJob()
    {
        TransferMonitor monitor;
        QAbstractItemModel* model = monitor.jobModel();
        QCOMPARE(model->rowCount(), 0);
        monitor.onChanged(QStringLiteral(":1.50"), 1, QStringLiteral("Copying"),
            1, 10, {}, false, {});
        QCOMPARE(model->rowCount(), 1);
        monitor.onChanged(QStringLiteral(":1.50"), 1, QStringLiteral("Copying"),
            5, 10, {}, false, {});
        QCOMPARE(model->rowCount(), 1);
        monitor.onChanged(QStringLiteral(":1.51"), 2, QStringLiteral("Copying too"),
            1, 10, {}, false, {});
        QCOMPARE(model->rowCount(), 2);
        monitor.onRemoved(QStringLiteral(":1.50"), 1);
        QCOMPARE(model->rowCount(), 1);
    }

    void ignoresMalformedJobs()
    {
        TransferMonitor monitor;
        monitor.onChanged(QStringLiteral("org.mica.fake"), -1, QStringLiteral("fake"),
            -1, -1, {}, false, {});
        QVERIFY(monitor.jobs().isEmpty());
    }
};

QTEST_GUILESS_MAIN(Transfers)
#include "transfers.moc"
