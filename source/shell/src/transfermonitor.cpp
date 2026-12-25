// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#include "transfermonitor.h"

#include <QDBusConnection>
#include <QDBusConnectionInterface>
#include <QDBusReply>
#include <QCoreApplication>
#include <QFileInfo>
#include <QDir>
#include <QStandardPaths>
#include <QDBusPendingCall>
#include <QDBusMessage>
#include <QVariantMap>
#include <algorithm>
#include <iterator>
#include <utility>

namespace {
const QString path = QStringLiteral("/org/mica/Files/Transfers");
const QString transferInterface = QStringLiteral("org.mica.Files.Transfers");
}

// A stable item model: one dataChanged per progress sample, never a whole-list
// reset, so the window's cards (and their graphs) keep their identity. Rows
// are keyed by the transfer's owner and id, the identity the bus provides.
class TransferJobsModel final : public QAbstractListModel {
public:
    explicit TransferJobsModel(QObject* parent) : QAbstractListModel(parent) {}

    int rowCount(const QModelIndex& parent = {}) const override
    {
        return parent.isValid() ? 0 : int(m_rows.size());
    }
    QVariant data(const QModelIndex& index, int role) const override
    {
        if (!index.isValid() || index.row() < 0 || index.row() >= m_rows.size()
            || role != Qt::UserRole + 1) {
            return {};
        }
        return m_rows.at(index.row());
    }
    QHash<int, QByteArray> roleNames() const override
    {
        return { { Qt::UserRole + 1, QByteArrayLiteral("modelData") } };
    }

    void add(const QVariantMap& job)
    {
        beginInsertRows({}, int(m_rows.size()), int(m_rows.size()));
        m_rows.append(job);
        endInsertRows();
    }
    void update(const QVariantMap& job)
    {
        for (int row = 0; row < m_rows.size(); ++row) {
            if (m_rows.at(row).value(QStringLiteral("owner")) != job.value(QStringLiteral("owner"))
                || m_rows.at(row).value(QStringLiteral("id")) != job.value(QStringLiteral("id"))) {
                continue;
            }
            m_rows[row] = job;
            emit dataChanged(index(row), index(row), { Qt::UserRole + 1 });
            return;
        }
        add(job);
    }
    void remove(const QString& owner, int id)
    {
        for (int row = 0; row < m_rows.size(); ++row) {
            if (m_rows.at(row).value(QStringLiteral("owner")).toString() != owner
                || m_rows.at(row).value(QStringLiteral("id")).toInt() != id) {
                continue;
            }
            beginRemoveRows({}, row, row);
            m_rows.removeAt(row);
            endRemoveRows();
            return;
        }
    }

private:
    QList<QVariantMap> m_rows;
};

TransferMonitor::TransferMonitor(QObject* parent, const QString& trustedExecutable)
    : QObject(parent)
    , m_model(new TransferJobsModel(this))
{
    // Files and shell normally live in the same installation directory.
    // Resolve canonical inode targets: an unrelated process may claim the
    // interface and forge the payload, but not its bus-assigned PID/executable.
    QString executable = trustedExecutable;
    if (executable.isEmpty()) {
        const QString sibling = QFileInfo(QCoreApplication::applicationFilePath()).dir()
            .filePath(QStringLiteral("mica-files"));
        executable = QFileInfo::exists(sibling)
            ? sibling : QStandardPaths::findExecutable(QStringLiteral("mica-files"));
    }
    m_trustedExecutable = QFileInfo(executable).canonicalFilePath();
    QDBusConnection bus = QDBusConnection::sessionBus();
    if (!bus.isConnected()) {
        return;
    }
    // QDBusMessage is appended by Qt to signal slots. Its service() is the
    // authenticated sender set by the bus; the payload owner is untrusted.
    bus.connect(QString(), path, transferInterface, QStringLiteral("Changed"), this,
        SLOT(receiveChanged(QString,int,QString,qlonglong,qlonglong,QString,bool,QString,QDBusMessage)));
    bus.connect(QString(), path, transferInterface, QStringLiteral("Snapshot"), this,
        SLOT(receiveSnapshot(QString,int,QString,qlonglong,qlonglong,QString,bool,QString,QDBusMessage)));
    bus.connect(QString(), path, transferInterface, QStringLiteral("Detail"), this,
        SLOT(receiveDetail(QString,int,QString,QString,int,bool,bool,QDBusMessage)));
    bus.connect(QString(), path, transferInterface, QStringLiteral("Removed"), this,
        SLOT(receiveRemoved(QString,int,QDBusMessage)));
    bus.connect(QStringLiteral("org.freedesktop.DBus"), QStringLiteral("/org/freedesktop/DBus"),
        QStringLiteral("org.freedesktop.DBus"), QStringLiteral("NameOwnerChanged"),
        this, SLOT(onOwnerChanged(QString,QString,QString)));
    // Recover active jobs if the shell was restarted while Explorer was copying.
    bus.send(QDBusMessage::createSignal(path, transferInterface, QStringLiteral("RequestSnapshot")));
}

QVariantMap TransferMonitor::jobMap(const Job& job) const
{
    return QVariantMap {
        { QStringLiteral("owner"), job.owner },
        { QStringLiteral("id"), job.id },
        { QStringLiteral("title"), job.title },
        { QStringLiteral("done"), double(job.done) },
        { QStringLiteral("total"), double(job.total) },
        { QStringLiteral("current"), job.current },
        { QStringLiteral("finished"), job.finished },
        { QStringLiteral("error"), job.error },
        { QStringLiteral("source"), job.source },
        { QStringLiteral("destination"), job.destination },
        { QStringLiteral("count"), job.count },
        { QStringLiteral("move"), job.move },
        { QStringLiteral("paused"), job.paused },
        { QStringLiteral("speed"), job.speedBytesPerSecond },
        { QStringLiteral("eta"), job.speedBytesPerSecond > 0 && job.total > job.done
            ? double(job.total - job.done) / job.speedBytesPerSecond : -1.0 },
    };
}

QVariantList TransferMonitor::jobs() const
{
    QVariantList result;
    for (const Job& job : m_jobs) {
        result.append(jobMap(job));
    }
    return result;
}

QAbstractItemModel* TransferMonitor::jobModel() const
{
    return m_model;
}

void TransferMonitor::refreshModel(const Job& job)
{
    if (m_model) {
        m_model->update(jobMap(job));
    }
}

void TransferMonitor::removeFromModel(const QString& owner, int id)
{
    if (m_model) {
        m_model->remove(owner, id);
    }
}

int TransferMonitor::activeCount() const
{
    return int(std::count_if(m_jobs.cbegin(), m_jobs.cend(),
        [](const Job& job) { return !job.finished; }));
}

bool TransferMonitor::isTrustedSignal(const QString& claimedOwner, const QDBusMessage& message)
{
    // Reject spoofed owner names even if the attacker knows a real Explorer's
    // unique session-bus name. DBus allocates message.service() itself.
    if (!claimedOwner.startsWith(QLatin1Char(':')) || message.type() != QDBusMessage::SignalMessage
        || message.service() != claimedOwner || m_trustedExecutable.isEmpty()) {
        return false;
    }
    if (m_trustedOwners.contains(claimedOwner)) {
        return true;
    }

    // One PID lookup per Explorer connection, never once per progress sample.
    // Checking the actual executable, rather than a self-registered well-known
    // bus name, prevents a different app from impersonating Mica Files.
    QDBusConnection bus = QDBusConnection::sessionBus();
    if (!bus.isConnected() || !bus.interface()) {
        return false;
    }
    const QDBusReply<uint> pid = bus.interface()->servicePid(claimedOwner);
    if (!pid.isValid() || pid.value() == 0) {
        return false;
    }
    const QFileInfo link(QStringLiteral("/proc/%1/exe").arg(pid.value()));
    const QString actual = link.canonicalFilePath();
    // An Explorer that was already running when Mica Files was updated: its
    // executable is the installed one, replaced in place, and the link then
    // reads "<installed path> (deleted)". The path is the identity here —
    // without this, a running Explorer's transfers silently stop being shown
    // the moment the package is updated under it.
    const QString replaced = m_trustedExecutable + QStringLiteral(" (deleted)");
    if (actual != m_trustedExecutable && link.symLinkTarget() != replaced) {
        return false;
    }
    m_trustedOwners.insert(claimedOwner);
    return true;
}

void TransferMonitor::receiveChanged(const QString& owner, int id, const QString& title,
    qlonglong done, qlonglong total, const QString& current, bool finished,
    const QString& error, const QDBusMessage& message)
{
    if (isTrustedSignal(owner, message)) {
        onChanged(owner, id, title, done, total, current, finished, error);
    }
}

void TransferMonitor::receiveSnapshot(const QString& owner, int id, const QString& title,
    qlonglong done, qlonglong total, const QString& current, bool finished,
    const QString& error, const QDBusMessage& message)
{
    if (isTrustedSignal(owner, message)) {
        onSnapshot(owner, id, title, done, total, current, finished, error);
    }
}

void TransferMonitor::receiveDetail(const QString& owner, int id, const QString& source,
    const QString& destination, int count, bool move, bool paused,
    const QDBusMessage& message)
{
    if (isTrustedSignal(owner, message)) {
        onDetail(owner, id, source, destination, count, move, paused);
    }
}

void TransferMonitor::receiveRemoved(const QString& owner, int id, const QDBusMessage& message)
{
    if (isTrustedSignal(owner, message)) {
        onRemoved(owner, id);
    }
}

void TransferMonitor::onChanged(const QString& owner, int id, const QString& title,
    qlonglong done, qlonglong total, const QString& current, bool finished, const QString& error)
{
    applyChanged(owner, id, title, done, total, current, finished, error);
}

void TransferMonitor::onSnapshot(const QString& owner, int id, const QString& title,
    qlonglong done, qlonglong total, const QString& current, bool finished, const QString& error)
{
    applyChanged(owner, id, title, done, total, current, finished, error);
}

void TransferMonitor::applyChanged(const QString& owner, int id, const QString& title,
    qlonglong done, qlonglong total, const QString& current, bool finished, const QString& error)
{
    if (!owner.startsWith(QLatin1Char(':')) || id < 1) {
        return;
    }
    const auto sameJob = [&](const Job& job) { return job.owner == owner && job.id == id; };
    auto it = std::find_if(m_jobs.begin(), m_jobs.end(), sameJob);
    if (it == m_jobs.end()) {
        if (m_jobs.size() >= 128) {
            auto stale = std::find_if(m_jobs.begin(), m_jobs.end(),
                [](const Job& job) { return job.finished; });
            if (stale == m_jobs.end()) return; // bound untrusted concurrent jobs
            m_jobs.erase(stale);
        }
        m_jobs.append(Job {});
        it = std::prev(m_jobs.end());
    }
    if (!it->sampleClock.isValid()) {
        it->sampleDone = done;
        it->sampleClock.start();
    } else if (!finished && done >= it->sampleDone && it->sampleClock.elapsed() >= 400) {
        const double sampled = double(done - it->sampleDone) * 1000.0 / it->sampleClock.elapsed();
        it->speedBytesPerSecond = it->speedBytesPerSecond == 0 ? sampled
            : 0.65 * it->speedBytesPerSecond + 0.35 * sampled;
        it->sampleDone = done;
        it->sampleClock.restart();
    }
    it->owner = owner;
    it->id = id;
    it->title = title.left(300);
    it->done = std::max<qlonglong>(0, done);
    it->total = std::max<qlonglong>(0, total);
    it->current = current.left(300);
    it->finished = finished;
    it->error = error.left(1000);
    refreshModel(*it);
    emit changed();
}

void TransferMonitor::onDetail(const QString& owner, int id, const QString& source,
    const QString& destination, int count, bool move, bool paused)
{
    if (!owner.startsWith(QLatin1Char(':')) || id < 1) {
        return;
    }
    auto it = std::find_if(m_jobs.begin(), m_jobs.end(),
        [&](const Job& job) { return job.owner == owner && job.id == id; });
    if (it == m_jobs.end()) {
        // A late or out-of-order detail: keep it for the job's own update,
        // which follows on the same bus.
        m_jobs.append(Job {});
        it = std::prev(m_jobs.end());
        it->owner = owner;
        it->id = id;
    }
    it->source = source.left(300);
    it->destination = destination.left(300);
    it->count = std::max(0, count);
    it->move = move;
    it->paused = paused;
    refreshModel(*it);
    emit changed();
}

void TransferMonitor::onRemoved(const QString& owner, int id)
{
    const qsizetype before = m_jobs.size();
    m_jobs.removeIf([&](const Job& job) { return job.owner == owner && job.id == id; });
    if (m_jobs.size() != before) {
        removeFromModel(owner, id);
        emit changed();
    }
}

void TransferMonitor::onOwnerChanged(const QString& name, const QString& oldOwner, const QString& newOwner)
{
    Q_UNUSED(oldOwner);
    if (!name.startsWith(QLatin1Char(':')) || !newOwner.isEmpty()) {
        return;
    }
    m_trustedOwners.remove(name);
    // An unexpectedly closed Explorer process must not leave a fake 'copying'
    // indicator on the taskbar. What it was doing becomes a failed action of
    // the shell's own — the window shows it, and nothing is asked of a name
    // that is gone — while its finished cards just go.
    bool altered = false;
    for (int row = int(m_jobs.size()) - 1; row >= 0; --row) {
        Job& job = m_jobs[row];
        if (job.owner != name) {
            continue;
        }
        if (!job.finished) {
            job.finished = true;
            job.error = QCoreApplication::translate("Shell",
                "File Manager closed before this transfer finished.");
            job.id = --m_nextReport;
            job.owner = QString();
            refreshModel(job);
        } else {
            const int id = job.id;
            m_jobs.removeAt(row);
            removeFromModel(name, id);
        }
        altered = true;
    }
    if (altered) {
        emit changed();
    }
}

void TransferMonitor::cancel(const QString& owner, int id)
{
    if (std::none_of(m_jobs.cbegin(), m_jobs.cend(),
            [&](const Job& job) { return job.owner == owner && job.id == id && !job.finished; })) {
        return;
    }
    call(owner, id, QStringLiteral("Cancel"));
}

void TransferMonitor::pause(const QString& owner, int id)
{
    if (hold(owner, id, true)) {
        call(owner, id, QStringLiteral("Pause"));
    }
}

void TransferMonitor::resume(const QString& owner, int id)
{
    if (hold(owner, id, false)) {
        call(owner, id, QStringLiteral("Resume"));
    }
}

void TransferMonitor::dismiss(const QString& owner, int id)
{
    // The shell's own report: there is no process to tell, it just goes.
    if (owner.isEmpty()) {
        onRemoved(owner, id);
        return;
    }
    if (std::none_of(m_jobs.cbegin(), m_jobs.cend(),
            [&](const Job& job) { return job.owner == owner && job.id == id && job.finished; })) {
        return;
    }
    // The user asked for this card to go, and gone it is: the process that
    // owns it is told (if it answers at all — it may have closed already),
    // but the card never stays because an answer is missing. A window that
    // can't be closed is worse than a stale entry in a process's own list.
    call(owner, id, QStringLiteral("Dismiss"));
    onRemoved(owner, id);
}

void TransferMonitor::report(const QString& title, const QString& message)
{
    Job job;
    job.owner = QString(); // ours: no D-Bus owner to answer
    job.id = --m_nextReport;
    job.title = title.left(300);
    job.error = message.left(1000);
    job.finished = true;
    m_jobs.append(job);
    refreshModel(m_jobs.last());
    emit changed();
}

void TransferMonitor::call(const QString& owner, int id, const QString& method)
{
    if (owner.isEmpty()) {
        return;
    }
    QDBusMessage msg = QDBusMessage::createMethodCall(owner, path, transferInterface, method);
    msg << id;
    QDBusConnection::sessionBus().asyncCall(msg);
}

// What the window shows now: the answer comes back as a Detail signal, but
// the button must feel immediate (and a failed call leaves the transfer
// running, which its next sample shows).
bool TransferMonitor::hold(const QString& owner, int id, bool paused)
{
    for (Job& job : m_jobs) {
        if (job.owner == owner && job.id == id && !job.finished) {
            if (job.paused != paused) {
                job.paused = paused;
                refreshModel(job);
                emit changed();
            }
            return true;
        }
    }
    return false;
}

#include "moc_transfermonitor.cpp"
