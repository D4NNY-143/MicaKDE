// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#include "updates.h"

#include <QFileInfo>
#include <QRegularExpression>

using mica::packages::Kind;
using mica::packages::Manager;

namespace {
// " pacman-7.0.0-1-x86_64  1.5 MiB  3.0 MiB/s 00:01 [####--] 42%"
const QRegularExpression& downloadLine()
{
    static const QRegularExpression re(QStringLiteral(R"(^\s*(\S+)\s+[\d.]+\s*[KMGTP]?i?B\s+.*?\]\s*(\d+)%)"));
    return re;
}
// "( 3/12) installing bash" (pacman), "  3/12" oder "(3/12)" (dnf)
const QRegularExpression& counterLine()
{
    static const QRegularExpression re(QStringLiteral(R"(^\(\s*(\d+)\s*/\s*(\d+)\)\s*(.*)$)"));
    return re;
}
// "Packages (12) ..." (pacman), "12 upgraded, ..." (dnf/apt)
const QRegularExpression& packageCount()
{
    static const QRegularExpression re(QStringLiteral(R"(^Packages \((\d+)\))"));
    return re;
}
// "bash 5.2.037-1 -> 5.2.037-2" (pacman)
const QRegularExpression& upgradableLine()
{
    static const QRegularExpression re(QStringLiteral(R"(^(\S+)\s+(\S+)\s+->\s+(\S+)$)"));
    return re;
}
} // namespace

Updates::Updates(QObject* parent)
    : QObject(parent)
    , m_manager(Manager::detect())
{
    if (!m_manager.valid()) {
        m_statusText = tr("No package manager was found");
    }
}

void Updates::say(const QString& phase, const QString& status, int progress)
{
    m_phase = phase;
    m_statusText = status;
    m_progress = qBound(0, progress, 100);
    emit changed();
}

void Updates::setActivity(const QString& activity)
{
    m_activity = activity;
    emit changed();
}

// Run `arguments` as root, with its output arriving as it comes.
void Updates::runAsRoot(const QStringList& arguments, const QString& was,
    std::function<void(int, const QString&)> done)
{
    auto* probe = new QProcess(this);
    connect(probe, QOverload<int, QProcess::ExitStatus>::of(&QProcess::finished), this,
        [this, probe, arguments, was, done](int code, QProcess::ExitStatus) {
            probe->deleteLater();
            const bool passwordless = code == 0;

            auto* run = new QProcess(this);
            QProcessEnvironment env = QProcessEnvironment::systemEnvironment();
            env.insert(QStringLiteral("LC_ALL"), QStringLiteral("C"));
            env.insert(QStringLiteral("LANG"), QStringLiteral("C"));
            for (const auto& e : m_manager.environment()) {
                env.insert(e.first, e.second);
            }
            run->setProcessEnvironment(env);
            run->setProcessChannelMode(QProcess::MergedChannels);

            auto* buffer = new QString;
            connect(run, &QProcess::readyReadStandardOutput, this, [this, run, buffer, was] {
                buffer->append(QString::fromLocal8Bit(run->readAllStandardOutput()));
                int cut = -1;
                for (int i = 0; i < buffer->size(); ++i) {
                    if (buffer->at(i) == QLatin1Char('\n') || buffer->at(i) == QLatin1Char('\r')) {
                        cut = i;
                    }
                }
                if (cut < 0) {
                    return;
                }
                const QString stueck = buffer->left(cut + 1);
                buffer->remove(0, cut + 1);
                for (const QString& roh : stueck.split(QRegularExpression(QStringLiteral("[\r\n]")), Qt::SkipEmptyParts)) {
                    if (was == QLatin1String("install")) {
                        parseInstallLine(roh);
                    }
                }
            });
            connect(run, QOverload<int, QProcess::ExitStatus>::of(&QProcess::finished), this,
                [this, run, buffer, done](int result, QProcess::ExitStatus) {
                    const QString rest = *buffer;
                    delete buffer;
                    if (!rest.isEmpty() && m_activity == QLatin1String("install")) {
                        for (const QString& roh : rest.split(QRegularExpression(QStringLiteral("[\r\n]")), Qt::SkipEmptyParts)) {
                            parseInstallLine(roh);
                        }
                    }
                    const QString out = QString::fromLocal8Bit(run->readAllStandardOutput());
                    run->deleteLater();
                    done(result, out);
                });

            // MICA_UPDATE_FAKE laesst einen Ersatzlauf zu (Pruefungen).
            QStringList befehl = arguments;
            const QString ersatz = QString::fromLocal8Bit(qgetenv("MICA_UPDATE_FAKE"));
            if (!ersatz.isEmpty()) {
                befehl = QStringList { ersatz } + arguments;
            }
            if (passwordless) {
                run->start(QStringLiteral("sudo"), QStringList { QStringLiteral("-n") } + befehl);
            } else {
                run->start(QStringLiteral("pkexec"), befehl);
            }
        });
    probe->start(QStringLiteral("sudo"), { QStringLiteral("-n"), QStringLiteral("true") });
}

// --------------------------------------------------------------- suchen --

void Updates::check()
{
    if (busy() || !m_manager.valid()) {
        return;
    }
    m_error.clear();
    setActivity(QStringLiteral("checking"));
    say(QStringLiteral("syncing"), tr("Refreshing package sources"), 0);
    runAsRoot(QStringList { m_manager.program } + m_manager.refresh(), QStringLiteral("check"),
        [this](int code, const QString& out) {
            if (code != 0) {
                m_error = out.trimmed().right(400);
                setActivity(QStringLiteral("idle"));
                say(QString(), tr("The package sources could not be refreshed"), 0);
                return;
            }
            listUpgradable();
        });
}

void Updates::listUpgradable()
{
    say(QStringLiteral("syncing"), tr("Finding available updates"), 0);
    auto* run = new QProcess(this);
    QProcessEnvironment env = QProcessEnvironment::systemEnvironment();
    env.insert(QStringLiteral("LC_ALL"), QStringLiteral("C"));
    env.insert(QStringLiteral("LANG"), QStringLiteral("C"));
    run->setProcessEnvironment(env);
    connect(run, QOverload<int, QProcess::ExitStatus>::of(&QProcess::finished), this,
        [this, run](int code, QProcess::ExitStatus) {
            const QString out = QString::fromLocal8Bit(run->readAllStandardOutput());
            const QString err = QString::fromLocal8Bit(run->readAllStandardError());
            run->deleteLater();
            m_updates.clear();
            // dnf meldet "es gibt Updates" mit Rueckgabewert 100.
            if (code != 0 && code != 100 && code != 1) {
                m_error = (err + out).trimmed().right(400);
            }
            for (const QString& zeile : out.split(QLatin1Char('\n'), Qt::SkipEmptyParts)) {
                QString name;
                QString von;
                QString nach;
                if (m_manager.parseOutdated(zeile, &name, &von, &nach)) {
                    QVariantMap eintrag;
                    eintrag.insert(QStringLiteral("name"), name);
                    eintrag.insert(QStringLiteral("from"), von);
                    eintrag.insert(QStringLiteral("to"), nach);
                    m_updates.append(eintrag);
                }
            }
            m_lastCheck = QDateTime::currentDateTime();
            m_checked = true;
            setActivity(QStringLiteral("idle"));
            if (!m_updates.isEmpty()) {
                m_totalPackages = m_updates.size();
                say(QStringLiteral("idle"), tr("%n update(s) available", "", m_updates.size()), 0);
            } else {
                say(QStringLiteral("idle"), tr("Everything is up to date"), 100);
            }
        });
    const QString ersatz = QString::fromLocal8Bit(qgetenv("MICA_UPDATE_FAKE"));
    const QStringList args = m_manager.listOutdated();
    if (ersatz.isEmpty()) {
        run->start(m_manager.program, args);
    } else {
        run->start(ersatz, QStringList { m_manager.program } + args);
    }
}

// ------------------------------------------------------------ installieren --

void Updates::install()
{
    if (busy() || !m_manager.valid()) {
        return;
    }
    m_error.clear();
    m_errors.clear();
    m_downloaded = 0;
    m_currentPercent = 0;
    m_done = 0;
    m_inHooks = false;
    m_needsRelogin = false;
    if (m_totalPackages == 0) {
        m_totalPackages = m_updates.size();
    }
    setActivity(QStringLiteral("install"));
    say(QStringLiteral("preparing"), tr("Preparing the update"), 0);
    runAsRoot(QStringList { m_manager.program } + m_manager.upgrade(), QStringLiteral("install"),
        [this](int code, const QString& out) {
            if (m_errors.isEmpty() && code != 0) {
                m_errors << out.trimmed().right(400);
            }
            finishInstall(code);
        });
}

void Updates::parseInstallLine(const QString& roh)
{
    const QString t = roh.trimmed();
    if (t.isEmpty()) {
        return;
    }

    // Gemeinsame Zeilen: Fehler und der Zaehler "(i/N)".
    if (t.startsWith(QLatin1String("error:")) || t.startsWith(QLatin1String("E:"))
        || t.startsWith(QLatin1String("Fehler:"))) {
        m_errors << t;
        return;
    }

    switch (m_manager.kind) {
    case Kind::Pacman: {
        if (t.contains(QLatin1String("Synchronizing package databases"))) {
            say(QStringLiteral("syncing"), tr("Updating package databases"), m_progress);
            return;
        }
        if (t.contains(QLatin1String("Starting full system upgrade"))) {
            say(QStringLiteral("preparing"), tr("Preparing the system update"), m_progress);
            return;
        }
        const auto pc = packageCount().match(t);
        if (pc.hasMatch()) {
            m_totalPackages = pc.captured(1).toInt();
            return;
        }
        if (t.contains(QLatin1String("Retrieving packages"))) {
            say(QStringLiteral("downloading"), tr("Downloading packages"), m_progress);
            return;
        }
        if (t.contains(QLatin1String("checking keys in keyring"))
            || t.contains(QLatin1String("checking package integrity"))
            || t.contains(QLatin1String("checking available disk space"))
            || t.contains(QLatin1String("loading package files"))) {
            say(QStringLiteral("verifying"), tr("Checking packages"), m_progress);
            return;
        }
        if (t.contains(QLatin1String("Running post-transaction hooks"))) {
            m_inHooks = true;
            say(QStringLiteral("hooks"), tr("Running hooks"), 100);
            return;
        }
        if (t.contains(QLatin1String("there is nothing to do"))) {
            say(QStringLiteral("cleaning"), tr("There was nothing to do"), 100);
            return;
        }
        const auto dl = downloadLine().match(roh);
        if (dl.hasMatch()) {
            const int pct = dl.captured(2).toInt();
            if (pct >= 100 && m_currentPercent < 100) {
                ++m_downloaded;
            }
            m_currentPercent = pct;
            const int gesamt = qMax(m_totalPackages, m_downloaded + 1);
            say(QStringLiteral("downloading"),
                tr("Downloading %1 (%2 %)").arg(dl.captured(1)).arg(pct),
                int((m_downloaded + pct / 100.0) * 100.0 / gesamt));
            return;
        }
        const auto c = counterLine().match(t);
        if (c.hasMatch()) {
            const int i = c.captured(1).toInt();
            const int n = c.captured(2).toInt();
            const QString rest = c.captured(3);
            if (m_inHooks) {
                hookText(rest);
                return;
            }
            if (rest.startsWith(QLatin1String("installing")) || rest.startsWith(QLatin1String("upgrading"))
                || rest.startsWith(QLatin1String("reinstalling")) || rest.startsWith(QLatin1String("downgrading"))
                || rest.startsWith(QLatin1String("removing"))) {
                if (rest.contains(QLatin1String("mica-"))) {
                    m_needsRelogin = true;
                }
                say(QStringLiteral("installing"), tr("%1 (%2 of %3)").arg(rest).arg(i).arg(n),
                    n > 0 ? int(i * 100.0 / n) : m_progress);
            }
            return;
        }
        break;
    }
    case Kind::Apt: {
        if (t.startsWith(QLatin1String("Reading package lists")) || t.startsWith(QLatin1String("Building dependency tree"))
            || t.startsWith(QLatin1String("Calculating upgrade")) || t.startsWith(QLatin1String("Reading state information"))) {
            say(QStringLiteral("preparing"), tr("Computing dependencies"), m_progress);
            return;
        }
        if (t.startsWith(QLatin1String("Get:"))) {
            // "Get:1 http://host/debian suite comp amd64 bash amd64 5.1-6 [1,234 kB]"
            static const QRegularExpression re(
                QStringLiteral(R"(^Get:\d+\s+\S+\s+\S+\s+\S+\s+(\S+)\s+\S+\s+(\S+))"));
            const auto m = re.match(t);
            ++m_downloaded;
            const int gesamt = qMax(m_totalPackages, m_downloaded);
            const QString paket = m.hasMatch() ? m.captured(1) : t;
            say(QStringLiteral("downloading"), tr("Downloading %1").arg(paket),
                int(m_downloaded * 100.0 / qMax(gesamt, 1)));
            return;
        }
        if (t.startsWith(QLatin1String("Unpacking "))) {
            ++m_done;
            say(QStringLiteral("installing"), tr("Unpacking %1").arg(aptName(t, QStringLiteral("Unpacking "))), aptPercent());
            return;
        }
        if (t.startsWith(QLatin1String("Setting up "))) {
            if (t.contains(QLatin1String("mica-"))) {
                m_needsRelogin = true;
            }
            say(QStringLiteral("installing"), tr("Setting up %1").arg(aptName(t, QStringLiteral("Setting up "))), aptPercent());
            return;
        }
        if (t.startsWith(QLatin1String("Processing triggers"))) {
            QString was = t;
            was.remove(QLatin1String("Processing triggers for "));
            say(QStringLiteral("hooks"), tr("Trigger: %1").arg(was.trimmed()), 100);
            return;
        }
        if (t.startsWith(QLatin1String("Withdrawing")) || t.startsWith(QLatin1String("Removing "))) {
            say(QStringLiteral("installing"), t, m_progress);
            return;
        }
        break;
    }
    case Kind::Dnf: {
        if (t.startsWith(QLatin1String("Dependencies resolved")) || t.startsWith(QLatin1String("Transaction Summary"))
            || t.startsWith(QLatin1String("Resolving dependencies"))) {
            say(QStringLiteral("preparing"), tr("Resolving dependencies"), m_progress);
            return;
        }
        if (t.startsWith(QLatin1String("Downloading")) || t.startsWith(QLatin1String("Downloading Packages"))) {
            say(QStringLiteral("downloading"), tr("Downloading packages"), m_progress);
            return;
        }
        if (t.startsWith(QLatin1String("Running transaction")) || t.startsWith(QLatin1String("Running scriptlet"))) {
            m_inHooks = t.contains(QLatin1String("scriptlet"));
            say(m_inHooks ? QStringLiteral("hooks") : QStringLiteral("installing"),
                m_inHooks ? tr("Running scripts") : tr("Transaction running"), m_progress);
            return;
        }
        if (t.startsWith(QLatin1String("Verifying"))) {
            say(QStringLiteral("verifying"), tr("Checking packages"), m_progress);
            return;
        }
        // "  Upgrading  : bash-5.2-2.fc42.x86_64   3/12"
        static const QRegularExpression re(
            QStringLiteral(R"(^(Preparing|Upgrading|Installing|Cleanup|Verifying|Removing)\s*:\s*(\S+)\s+(\d+)/(\d+))"));
        const auto m = re.match(t);
        if (m.hasMatch()) {
            const int i = m.captured(3).toInt();
            const int n = m.captured(4).toInt();
            const QString paket = m.captured(2);
            if (paket.contains(QLatin1String("mica-"))) {
                m_needsRelogin = true;
            }
            say(QStringLiteral("installing"),
                tr("%1: %2 (%3 of %4)").arg(m.captured(1), paket).arg(i).arg(n),
                n > 0 ? int(i * 100.0 / n) : m_progress);
            return;
        }
        break;
    }
    case Kind::Zypper: {
        if (t.startsWith(QLatin1String("Loading repository data")) || t.startsWith(QLatin1String("Reading installed packages"))) {
            say(QStringLiteral("syncing"), tr("Reading package data"), m_progress);
            return;
        }
        if (t.startsWith(QLatin1String("Retrieving")) || t.contains(QLatin1String("Retrieving package"))) {
            const auto dl = downloadLine().match(roh);
            if (dl.hasMatch()) {
                const int pct = dl.captured(2).toInt();
                if (pct >= 100 && m_currentPercent < 100) {
                    ++m_downloaded;
                }
                m_currentPercent = pct;
                const int gesamt = qMax(m_totalPackages, m_downloaded + 1);
                say(QStringLiteral("downloading"),
                    tr("Downloading %1 (%2 %)").arg(dl.captured(1)).arg(pct),
                    int((m_downloaded + pct / 100.0) * 100.0 / gesamt));
            } else {
                say(QStringLiteral("downloading"), tr("Downloading packages"), m_progress);
            }
            return;
        }
        if (t.startsWith(QLatin1String("Installing:")) || t.startsWith(QLatin1String("Updating:"))) {
            const QString paket = t.section(QLatin1Char(':'), 1).trimmed();
            ++m_done;
            const int gesamt = qMax(m_totalPackages, m_done);
            say(QStringLiteral("installing"), tr("Installing %1").arg(paket),
                int(m_done * 100.0 / qMax(gesamt, 1)));
            return;
        }
        if (t.startsWith(QLatin1String("Additional rpm output"))) {
            say(QStringLiteral("hooks"), tr("Running scripts"), 100);
            return;
        }
        break;
    }
    case Kind::None:
        break;
    }
}

// "Setting up bash (5.2.037-2)" -> "bash"
// "Unpacking bash (5.1-6) ..." mit keyword "Unpacking " -> "bash"
QString Updates::aptName(const QString& zeile, const QString& schluessel)
{
    QString rest = zeile;
    rest.remove(0, schluessel.size());
    const int klammer = rest.indexOf(QLatin1String(" ("));
    return klammer > 0 ? rest.left(klammer).trimmed() : rest.trimmed();
}

int Updates::aptPercent() const
{
    const int gesamt = qMax(m_totalPackages, m_done);
    return int(m_done * 100.0 / qMax(gesamt, 1));
}

void Updates::hookText(const QString& rest)
{
    const QString unten = rest.toLower();
    if (unten.contains(QLatin1String("uki")) || unten.contains(QLatin1String("unified kernel"))) {
        say(QStringLiteral("hooks"), tr("Updating the UKI"), 100);
    } else if (unten.contains(QLatin1String("mkinitcpio")) || unten.contains(QLatin1String("initramfs"))
        || unten.contains(QLatin1String("initrd"))) {
        say(QStringLiteral("hooks"), tr("Building the initramfs"), 100);
    } else {
        say(QStringLiteral("hooks"), tr("Hook: %1").arg(rest), 100);
    }
}

void Updates::finishInstall(int code)
{
    if (code != 0) {
        m_error = m_errors.join(QLatin1Char('\n')).right(600);
        if (m_error.isEmpty()) {
            m_error = tr("The package manager exited with code %1").arg(code);
        }
        setActivity(QStringLiteral("idle"));
        say(QString(), tr("The update failed"), m_progress);
        return;
    }
    cleanCache();
}

void Updates::cleanCache()
{
    say(QStringLiteral("cleaning"), tr("Cleaning the package cache"), 100);
    // Erst die alten Versions, dann was nicht mehr installed ist.
    QList<QStringList> schritte;
    for (const QStringList& c : m_manager.clean(false)) {
        schritte.append(c);
    }
    for (const QStringList& c : m_manager.clean(true)) {
        schritte.append(c);
    }
    if (schritte.isEmpty()) {
        fertigAufraeumen();
        return;
    }
    cleanSchritte(schritte);
}

void Updates::cleanSchritte(QList<QStringList> schritte)
{
    if (schritte.isEmpty()) {
        fertigAufraeumen();
        return;
    }
    const QStringList befehl = schritte.takeFirst();
    runAsRoot(befehl, QStringLiteral("clean"),
        [this, schritte](int, const QString&) mutable { cleanSchritte(schritte); });
}

void Updates::fertigAufraeumen()
{
    m_updates.clear();
    m_totalPackages = 0;
    m_lastCheck = QDateTime::currentDateTime();
    m_checked = true;
    setActivity(QStringLiteral("idle"));
    say(QStringLiteral("idle"), tr("The update is complete"), 100);
}
