// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QAbstractItemModel>
#include <QObject>
#include <QVariantList>
#include <QList>
#include <QElapsedTimer>
#include <QString>
#include <QSet>
#include <QDBusMessage>

// The window's rows: a stable item model so a progress sample changes one
// row instead of replacing them all (defined in transfermonitor.cpp).
class TransferJobsModel;

// Aggregates transfer updates from every mica-files process over session D-Bus.
// An Explorer window owns the actual I/O; the shell only displays the jobs.
class TransferMonitor : public QObject {
    Q_OBJECT
    Q_PROPERTY(QVariantList jobs READ jobs NOTIFY changed)
    Q_PROPERTY(int activeCount READ activeCount NOTIFY changed)
    // The same jobs as a stable item model: ordinary progress emits
    // dataChanged for one row, rather than replacing a ListView's whole
    // JavaScript array every 100 ms (the window's cards then keep their
    // identity, and their graph keeps its history).
    Q_PROPERTY(QAbstractItemModel* jobModel READ jobModel CONSTANT)

public:
    // trustedExecutable is used by the private-bus tests. The desktop defaults
    // to the installed mica-files executable, not a service name claimed by a client.
    explicit TransferMonitor(QObject* parent = nullptr, const QString& trustedExecutable = {});
    QVariantList jobs() const;
    QAbstractItemModel* jobModel() const;
    int activeCount() const;
    Q_INVOKABLE void cancel(const QString& owner, int id);
    Q_INVOKABLE void pause(const QString& owner, int id);
    Q_INVOKABLE void resume(const QString& owner, int id);
    Q_INVOKABLE void dismiss(const QString& owner, int id);
    // Something the shell itself knows about a file operation — one that
    // never started at all: shown by the same window as a failed action,
    // since file operations never use a notification.
    Q_INVOKABLE void report(const QString& title, const QString& message);

public Q_SLOTS:
    void onChanged(const QString& owner, int id, const QString& title,
        qlonglong done, qlonglong total, const QString& current, bool finished, const QString& error);
    void onSnapshot(const QString& owner, int id, const QString& title,
        qlonglong done, qlonglong total, const QString& current, bool finished, const QString& error);
    void onDetail(const QString& owner, int id, const QString& source,
        const QString& destination, int count, bool move, bool paused);
    void onRemoved(const QString& owner, int id);
    void receiveChanged(const QString& owner, int id, const QString& title,
        qlonglong done, qlonglong total, const QString& current, bool finished,
        const QString& error, const QDBusMessage& message);
    void receiveSnapshot(const QString& owner, int id, const QString& title,
        qlonglong done, qlonglong total, const QString& current, bool finished,
        const QString& error, const QDBusMessage& message);
    void receiveDetail(const QString& owner, int id, const QString& source,
        const QString& destination, int count, bool move, bool paused,
        const QDBusMessage& message);
    void receiveRemoved(const QString& owner, int id, const QDBusMessage& message);
    void onOwnerChanged(const QString& name, const QString& oldOwner, const QString& newOwner);

signals:
    void changed();

private:
    bool isTrustedSignal(const QString& claimedOwner, const QDBusMessage& message);
    void call(const QString& owner, int id, const QString& method);
    bool hold(const QString& owner, int id, bool paused);
    void applyChanged(const QString& owner, int id, const QString& title,
        qlonglong done, qlonglong total, const QString& current, bool finished, const QString& error);
    struct Job {
        QString owner;
        int id = 0;
        QString title;
        qlonglong done = 0;
        qlonglong total = 0;
        QString current;
        bool finished = false;
        QString error;
        // The shell's window: where the items come from and go, and whether
        // the user paused it.
        QString source;
        QString destination;
        int count = 0;
        bool move = false;
        bool paused = false;
        QElapsedTimer sampleClock;
        qlonglong sampleDone = 0;
        double speedBytesPerSecond = 0;
    };
    QVariantMap jobMap(const Job& job) const;
    // The window keeps its rows across samples; the model tells it which one
    // changed.
    void refreshModel(const Job& job);
    void removeFromModel(const QString& owner, int id);
    QList<Job> m_jobs;
    TransferJobsModel* m_model = nullptr;
    int m_nextReport = 0; // the shell's own reports (a transfer that never started)
    QString m_trustedExecutable;
    QSet<QString> m_trustedOwners;
};
