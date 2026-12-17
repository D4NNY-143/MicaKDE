// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#include "gaming.h"
#include "privileged.h"

#include <QClipboard>
#include <QCryptographicHash>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QGuiApplication>
#include <QHash>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QProcess>
#include <QRegularExpression>
#include <QSettings>
#include <QStandardPaths>
#include <QUrl>

namespace {

// Woher ein Proton-Build kommt. Valve veroeffentlicht kein Archiv — sein
// Proton kommt mit Steam —, deshalb wird das von Steam uebernommen. Alles
// andere ist ein GitHub-Archiv, das hier geholt und entpackt wird.
struct Source {
    const char* id;
    const char* name;
    const char* description;
    const char* repo; // "besitzer/name", leer bei Valve
    bool recommended;
};

const Source buildSources[] = {
    { "cachyos",
      QT_TRANSLATE_NOOP("Gaming", "Proton-CachyOS"),
      QT_TRANSLATE_NOOP("Gaming", "CachyOS' Proton, built for this distribution, with the latest fixes"),
      "CachyOS/proton-cachyos", true },
    { "ge",
      QT_TRANSLATE_NOOP("Gaming", "Proton-GE"),
      QT_TRANSLATE_NOOP("Gaming", "GloriousEggroll's Proton, with the extra patches and media codecs"),
      "GloriousEggroll/proton-ge-custom", false },
    { "em",
      QT_TRANSLATE_NOOP("Gaming", "Proton-EM"),
      QT_TRANSLATE_NOOP("Gaming", "Experimental Proton with FSR 4, Wine Wayland and further patches"),
      "BananaWorks07/Proton", false },
    { "wineland",
      QT_TRANSLATE_NOOP("Gaming", "Proton-Wineland"),
      QT_TRANSLATE_NOOP("Gaming", "Proton with native Wayland support and better integration into the system"),
      "nanomatters/proton-cachyos", false },
    { "dw",
      QT_TRANSLATE_NOOP("Gaming", "DW-Proton"),
      QT_TRANSLATE_NOOP("Gaming", "Dawn Winery's Proton with further game fixes"),
      "dawn-winery/dwproton-mirror", false },
    { "rtsp",
      QT_TRANSLATE_NOOP("Gaming", "Proton-RTSP"),
      QT_TRANSLATE_NOOP("Gaming", "Proton based on Experimental, with patches for VRChat and media playback"),
      "SpookySkeletons/proton-rtsp", false },
    { "valve",
      QT_TRANSLATE_NOOP("Gaming", "Proton (Valve)"),
      QT_TRANSLATE_NOOP("Gaming", "Valve's own Proton; it comes with Steam and is taken over from there"),
      "", false },
};

// Welche Prozessorstufe hier laeuft. Mehrere Quellen veroeffentlichen mehrere
// Versions; gewaehlt wird die beste, die diese Maschine vertraegt.
QString cpuLevel()
{
#if defined(__x86_64__)
    if (__builtin_cpu_supports("avx2") && __builtin_cpu_supports("bmi") && __builtin_cpu_supports("bmi2")) {
        return QStringLiteral("x86_64_v3");
    }
    return QStringLiteral("x86_64");
#elif defined(__aarch64__)
    return QStringLiteral("aarch64");
#else
    return QStringLiteral("x86_64");
#endif
}

// Die Endungen, mit denen diese Quellen ihre Archive veroeffentlichen.
QString archiveExt(const QString& name)
{
    static const QStringList ends = { QStringLiteral(".tar.gz"), QStringLiteral(".tar.xz"),
        QStringLiteral(".tar.zst"), QStringLiteral(".tar.bz2"), QStringLiteral(".tar.lz4"),
        QStringLiteral(".tgz"), QStringLiteral(".zip"), QStringLiteral(".tar") };
    for (const QString& end : ends) {
        if (name.endsWith(end)) {
            return end;
        }
    }
    return {};
}

// Wie die Datei einer Fassung heisst, ohne Archivendung; $tag wird ersetzt.
// Die beste Fassung zuerst.
QStringList assetPatterns(const QString& id)
{
    const QString stufe = cpuLevel();
    const bool arm = stufe == QLatin1String("aarch64");
    const bool v3 = stufe == QLatin1String("x86_64_v3");
    if (id == QLatin1String("cachyos")) {
        if (arm) {
            return { QStringLiteral("proton-$tag-arm64") };
        }
        return v3 ? QStringList { QStringLiteral("proton-$tag-x86_64_v3"), QStringLiteral("proton-$tag-x86_64") }
                  : QStringList { QStringLiteral("proton-$tag-x86_64") };
    }
    if (id == QLatin1String("ge")) {
        return arm ? QStringList { QStringLiteral("$tag-aarch64") }
                   : QStringList { QStringLiteral("$tag-x86_64"), QStringLiteral("$tag") };
    }
    if (id == QLatin1String("em")) {
        return { QStringLiteral("proton-$tag") };
    }
    if (id == QLatin1String("wineland")) {
        return v3 ? QStringList { QStringLiteral("proton-$tag-x86_64_v3"),
                     QStringLiteral("proton-$tag-x86_64_wow64"), QStringLiteral("proton-$tag-x86_64") }
                  : QStringList { QStringLiteral("proton-$tag-x86_64"), QStringLiteral("proton-$tag-x86_64_wow64") };
    }
    if (id == QLatin1String("dw")) {
        return { QStringLiteral("$tag-x86_64") };
    }
    if (id == QLatin1String("rtsp")) {
        return { QStringLiteral("$tag") };
    }
    return {};
}

// Welche Fassung (Prozessorstufe) eine Datei ist, fuer die Anzeige.
QString variantLabel(const QString& name)
{
    if (name.contains(QStringLiteral("_v3"))) {
        return QStringLiteral("x86-64-v3");
    }
    if (name.contains(QStringLiteral("wow64"))) {
        return QStringLiteral("x86-64 (wow64)");
    }
    if (name.contains(QStringLiteral("aarch64")) || name.contains(QStringLiteral("arm64"))) {
        return QStringLiteral("arm64");
    }
    return QStringLiteral("x86-64");
}

const Source* sourceById(const QString& id)
{
    for (const Source& source : buildSources) {
        if (QString::fromLatin1(source.id) == id) {
            return &source;
        }
    }
    return nullptr;
}

// Zu welcher Quelle ein Ordner in compatibilitytools.d gehoert.
QString sourceOfFolder(const QString& dir)
{
    const QString d = dir.toLower();
    if (d.contains(QStringLiteral("wineland"))) {
        return QStringLiteral("wineland");
    }
    if (d.contains(QStringLiteral("ge-proton"))) {
        return QStringLiteral("ge");
    }
    if (d.contains(QStringLiteral("dwproton")) || d.contains(QStringLiteral("dw-proton"))) {
        return QStringLiteral("dw");
    }
    if (d.contains(QStringLiteral("rtsp"))) {
        return QStringLiteral("rtsp");
    }
    if (d.contains(QStringLiteral("proton-em")) || d.startsWith(QStringLiteral("em-"))
        || d.startsWith(QStringLiteral("proton-em"))) {
        return QStringLiteral("em");
    }
    if (d.contains(QStringLiteral("cachyos"))) {
        return QStringLiteral("cachyos");
    }
    return QString();
}

QString run(const QString& program, const QStringList& arguments)
{
    QProcess process;
    process.start(program, arguments);
    if (!process.waitForFinished(300000)) {
        process.kill();
        return {};
    }
    return QString::fromUtf8(process.readAllStandardOutput());
}

QString cacheDir()
{
    const QString path = QDir::homePath() + QStringLiteral("/.cache/mica/proton");
    QDir().mkpath(path);
    return path;
}

// Die Schalter, die man fuer Proton und DXVK setzt, als Startoptionen.
struct Switch {
    const char* id;
    const char* value;
    const char* label;
};

const Switch switches[] = {
    { "MANGOHUD", "1", QT_TRANSLATE_NOOP("Gaming", "Show MangoHud's overlay") },
    { "DXVK_HUD", "fps,frametime", QT_TRANSLATE_NOOP("Gaming", "Show frame rate and frame times (DXVK)") },
    { "PROTON_USE_WINED3D", "1", QT_TRANSLATE_NOOP("Gaming", "WineD3D instead of DXVK (older cards)") },
    { "PROTON_ENABLE_NVAPI", "1", QT_TRANSLATE_NOOP("Gaming", "NVIDIA's DLSS (NVAPI)") },
    { "WINE_FULLSCREEN_FSR", "1", QT_TRANSLATE_NOOP("Gaming", "Upscale the image with FSR") },
    { "DXVK_ASYNC", "1", QT_TRANSLATE_NOOP("Gaming", "Build shaders in the background (fewer stutters)") },
    { "PROTON_NO_ESYNC", "1", QT_TRANSLATE_NOOP("Gaming", "Turn off esync") },
    { "PROTON_LOG", "1", QT_TRANSLATE_NOOP("Gaming", "Write a log into the home directory") },
};

} // namespace

Gaming::Gaming(QObject* parent)
    : QObject(parent)
    , m_manager(mica::packages::Manager::detect())
{
    for (const Source& source : buildSources) {
        QVariantMap eintrag;
        eintrag.insert(QStringLiteral("id"), QString::fromLatin1(source.id));
        eintrag.insert(QStringLiteral("name"), QCoreApplication::translate("Gaming", source.name));
        eintrag.insert(QStringLiteral("description"), QCoreApplication::translate("Gaming", source.description));
        eintrag.insert(QStringLiteral("downloadable"), !QString::fromLatin1(source.repo).isEmpty());
        eintrag.insert(QStringLiteral("recommended"), source.recommended);
        m_sources.append(eintrag);
    }
    readOptions();
    refresh();
}

QString Gaming::directory() const
{
    return QDir::homePath() + QStringLiteral("/.local/share/Steam/compatibilitytools.d");
}

void Gaming::refresh()
{
    m_mangoHud = !QStandardPaths::findExecutable(QStringLiteral("mangohud")).isEmpty();
    m_steam = !QStandardPaths::findExecutable(QStringLiteral("steam")).isEmpty();
    readDefault();
    readTools();
    readSteamBuilds();
    emit changed();
}

// ------------------------------------------------------------- installed --

void Gaming::readTools()
{
    QVariantList list;
    const QDir base(directory());
    const QFileInfoList entries = base.entryInfoList(QDir::Dirs | QDir::NoDotAndDotDot, QDir::Name);
    for (const QFileInfo& entry : entries) {
        const QString vdfPath = entry.absoluteFilePath() + QStringLiteral("/compatibilitytool.vdf");
        QFile vdf(vdfPath);
        if (!vdf.open(QIODevice::ReadOnly)) {
            continue;
        }
        const QString text = QString::fromUtf8(vdf.readAll());
        QString name = entry.fileName();
        const int tools = text.indexOf(QStringLiteral("\"compat_tools\""));
        if (tools >= 0) {
            const QRegularExpression quoted(QStringLiteral("\"([^\"]+)\""));
            auto match = quoted.match(text, tools + 14);
            if (match.hasMatch()) {
                name = match.captured(1);
            }
        }
        QString version;
        QFile versionFile(entry.absoluteFilePath() + QStringLiteral("/version"));
        if (versionFile.open(QIODevice::ReadOnly)) {
            version = QString::fromUtf8(versionFile.readAll()).trimmed().section(u' ', 1);
        }
        list.append(QVariantMap{
            { QStringLiteral("dir"), entry.fileName() },
            { QStringLiteral("name"), name },
            { QStringLiteral("version"), version },
            { QStringLiteral("source"), sourceOfFolder(entry.fileName()) },
            { QStringLiteral("isDefault"), name == m_default },
            { QStringLiteral("update"), false },
        });
    }
    m_tools = list;
}

// Was Steam mitgebracht hat: seine eigenen Proton-Builds, zum Uebernehmen.
void Gaming::readSteamBuilds()
{
    QVariantList list;
    const QStringList roots = {
        QDir::homePath() + QStringLiteral("/.local/share/Steam/steamapps/common"),
        QDir::homePath() + QStringLiteral("/.steam/root/steamapps/common"),
        QDir::homePath() + QStringLiteral("/.steam/steam/steamapps/common"),
    };
    QStringList gesehen;
    for (const QString& root : roots) {
        const QDir base(root);
        if (!base.exists()) {
            continue;
        }
        const QFileInfoList entries = base.entryInfoList(QStringList { QStringLiteral("Proton*") },
            QDir::Dirs | QDir::NoDotAndDotDot, QDir::Name);
        for (const QFileInfo& entry : entries) {
            if (gesehen.contains(entry.fileName())) {
                continue;
            }
            if (!QFileInfo::exists(entry.absoluteFilePath() + QStringLiteral("/proton"))) {
                continue;
            }
            gesehen << entry.fileName();
            QString version;
            QFile versionFile(entry.absoluteFilePath() + QStringLiteral("/version"));
            if (versionFile.open(QIODevice::ReadOnly)) {
                version = QString::fromUtf8(versionFile.readAll()).trimmed();
            }
            list.append(QVariantMap{
                { QStringLiteral("dir"), entry.fileName() },
                { QStringLiteral("path"), entry.absoluteFilePath() },
                { QStringLiteral("name"), entry.fileName() },
                { QStringLiteral("version"), version },
            });
        }
    }
    m_steamBuilds = list;
}

// -------------------------------------------------------------- Versions --

QVariantList Gaming::fetchVersions(const QString& repo, const QStringList& patterns)
{
    QVariantList list;
    if (repo.isEmpty() || patterns.isEmpty()) {
        return list;
    }
    const QString api = QStringLiteral("https://api.github.com/repos/%1/releases?per_page=40").arg(repo);
    const QString json = run(QStringLiteral("curl"), { QStringLiteral("-fsSL"), api });
    if (json.isEmpty()) {
        return list;
    }
    const QJsonDocument document = QJsonDocument::fromJson(json.toUtf8());
    if (!document.isArray()) {
        return list;
    }
    for (const QJsonValue& value : document.array()) {
        const QJsonObject release = value.toObject();
        if (release.value(QStringLiteral("draft")).toBool()) {
            continue;
        }
        // Alle Dateien der Veroeffentlichung, ohne Beta-Dateien.
        QHash<QString, QJsonObject> assets;
        for (const QJsonValue& assetValue : release.value(QStringLiteral("assets")).toArray()) {
            const QJsonObject asset = assetValue.toObject();
            const QString name = asset.value(QStringLiteral("name")).toString();
            if (name.contains(QStringLiteral("beta"))) {
                continue;
            }
            assets.insert(name, asset);
        }
        // Die beste Fassung: der Name ohne Archivendung muss genau passen.
        const QString tag = release.value(QStringLiteral("tag_name")).toString();
        QString name;
        QString end;
        for (const QString& pattern : patterns) {
            const QString want = QString(pattern).replace(QStringLiteral("$tag"), tag);
            for (auto it = assets.constBegin(); it != assets.constEnd(); ++it) {
                const QString candidate = archiveExt(it.key());
                if (!candidate.isEmpty() && it.key().chopped(candidate.size()) == want) {
                    name = it.key();
                    end = candidate;
                    break;
                }
            }
            if (!name.isEmpty()) {
                break;
            }
        }
        if (name.isEmpty()) {
            continue;
        }
        // Die Pruefsumme: heisst wie die Datei ohne Endung, oder wie die Datei
        // mit angehaengtem .sha512sum / .sha256sum.
        QString shaUrl;
        QString algo;
        const QString stem = name.chopped(end.size());
        for (auto it = assets.constBegin(); it != assets.constEnd(); ++it) {
            const QString asset = it.key();
            QString bare;
            if (asset.endsWith(QStringLiteral(".sha512sum"))) {
                bare = asset.chopped(10);
                algo = QStringLiteral("sha512");
            } else if (asset.endsWith(QStringLiteral(".sha256sum"))) {
                bare = asset.chopped(10);
                algo = QStringLiteral("sha256");
            } else {
                continue;
            }
            if (bare == stem || bare == name) {
                shaUrl = it->value(QStringLiteral("browser_download_url")).toString();
                break;
            }
        }
        const QJsonObject chosen = assets.value(name);
        QVariantMap eintrag;
        eintrag.insert(QStringLiteral("tag"), tag);
        eintrag.insert(QStringLiteral("date"), release.value(QStringLiteral("published_at")).toString().left(10));
        eintrag.insert(QStringLiteral("size"), qint64(chosen.value(QStringLiteral("size")).toDouble()));
        eintrag.insert(QStringLiteral("url"), chosen.value(QStringLiteral("browser_download_url")).toString());
        eintrag.insert(QStringLiteral("sha"), shaUrl);
        eintrag.insert(QStringLiteral("algo"), algo);
        eintrag.insert(QStringLiteral("file"), name);
        eintrag.insert(QStringLiteral("variant"), variantLabel(name));
        list.append(eintrag);
    }
    return list;
}

void Gaming::loadVersions(const QString& source)
{
    const Source* chosen = sourceById(source);
    if (!chosen) {
        return;
    }
    m_versionsOf = source;
    const QVariantList frisch = fetchVersions(QString::fromLatin1(chosen->repo), assetPatterns(source));
    QVariantList mitStand;
    for (const QVariant& wert : frisch) {
        QVariantMap eintrag = wert.toMap();
        const QString tag = eintrag.value(QStringLiteral("tag")).toString();
        bool da = false;
        for (const QVariant& toolWert : std::as_const(m_tools)) {
            const QVariantMap tool = toolWert.toMap();
            if (!tag.isEmpty()
                && (tool.value(QStringLiteral("version")).toString().contains(tag, Qt::CaseInsensitive)
                    || tool.value(QStringLiteral("dir")).toString().contains(tag, Qt::CaseInsensitive))) {
                da = true;
            }
        }
        eintrag.insert(QStringLiteral("installed"), da);
        mitStand.append(eintrag);
    }
    m_versions = mitStand;
    if (m_versions.isEmpty()) {
        emit failed(tr("The version list could not be fetched"));
    }
    emit changed();
}

// ----------------------------------------------------------- Herunterladen --

void Gaming::installNewest(const QString& source)
{
    const Source* chosen = sourceById(source);
    if (!chosen || m_busy) {
        return;
    }
    const QVariantList versionen = fetchVersions(QString::fromLatin1(chosen->repo), assetPatterns(source));
    if (versionen.isEmpty()) {
        emit failed(tr("The version list could not be fetched"));
        return;
    }
    installVersion(source, versionen.first().toMap().value(QStringLiteral("tag")).toString());
}

void Gaming::installVersion(const QString& source, const QString& tag)
{
    const Source* chosen = sourceById(source);
    if (!chosen || m_busy) {
        return;
    }
    const QString repo = QString::fromLatin1(chosen->repo);
    const QString label = QCoreApplication::translate("Gaming", chosen->name);
    if (repo.isEmpty()) {
        emit failed(tr("This build comes from Steam and is taken over from there"));
        return;
    }
    if (tag.isEmpty()) {
        emit failed(tr("No version given"));
        return;
    }

    begin();
    m_progress = tr("Looking for %1…").arg(tag);
    emit changed();

    QString url;
    QString shaUrl;
    QString algo;
    const QVariantList versionen = fetchVersions(repo, assetPatterns(source));
    for (const QVariant& wert : versionen) {
        const QVariantMap eintrag = wert.toMap();
        if (eintrag.value(QStringLiteral("tag")).toString() == tag) {
            url = eintrag.value(QStringLiteral("url")).toString();
            shaUrl = eintrag.value(QStringLiteral("sha")).toString();
            algo = eintrag.value(QStringLiteral("algo")).toString();
        }
    }
    if (url.isEmpty()) {
        emit failed(tr("No file was found for this version"));
        end();
        return;
    }

    const QString archiv = cacheDir() + QStringLiteral("/") + QFileInfo(url).fileName();
    m_progress = tr("Downloading %1…").arg(QFileInfo(url).fileName());
    emit changed();
    run(QStringLiteral("curl"), { QStringLiteral("-fL"), QStringLiteral("--retry"), QStringLiteral("2"),
                                  QStringLiteral("-o"), archiv, url });
    if (!QFileInfo::exists(archiv) || QFileInfo(archiv).size() == 0) {
        emit failed(tr("The download failed"));
        end();
        return;
    }

    if (!shaUrl.isEmpty()) {
        m_progress = tr("Checking the file…");
        emit changed();
        const QString sumText = run(QStringLiteral("curl"), { QStringLiteral("-fsSL"), shaUrl });
        const QString erwartet = sumText.split(QRegularExpression(QStringLiteral("\\s+")), Qt::SkipEmptyParts).value(0);
        const bool sha256 = algo == QLatin1String("sha256");
        const int laenge = sha256 ? 64 : 128;
        if (erwartet.size() == laenge) {
            QFile datei(archiv);
            if (datei.open(QIODevice::ReadOnly)) {
                QCryptographicHash hash(sha256 ? QCryptographicHash::Sha256 : QCryptographicHash::Sha512);
                hash.addData(&datei);
                if (QString::fromLatin1(hash.result().toHex()).compare(erwartet, Qt::CaseInsensitive) != 0) {
                    emit failed(tr("The file does not match its checksum"));
                    QFile::remove(archiv);
                    end();
                    return;
                }
            }
        }
    }

    m_progress = tr("Unpacking…");
    emit changed();
    const QString staging = cacheDir() + QStringLiteral("/unpack");
    QDir(staging).removeRecursively();
    QDir().mkpath(staging);
    const QString liste = run(QStringLiteral("tar"), { QStringLiteral("-tf"), archiv });
    if (liste.isEmpty()) {
        emit failed(tr("The archive could not be read"));
        end();
        return;
    }
    const QString oben = liste.section(u'\n', 0, 0).section(u'/', 0, 0).trimmed();
    run(QStringLiteral("tar"), { QStringLiteral("-xf"), archiv, QStringLiteral("-C"), staging });
    if (oben.isEmpty()
        || !QFileInfo::exists(staging + QStringLiteral("/") + oben + QStringLiteral("/compatibilitytool.vdf"))) {
        emit failed(tr("The archive held no Proton build"));
        QDir(staging).removeRecursively();
        end();
        return;
    }

    QDir().mkpath(directory());
    const QString ziel = directory() + QStringLiteral("/") + oben;
    QDir(ziel).removeRecursively();
    if (!QDir(staging + QStringLiteral("/") + oben).rename(staging + QStringLiteral("/") + oben, ziel)) {
        emit failed(tr("The build could not be moved into place"));
        QDir(staging).removeRecursively();
        end();
        return;
    }
    QDir(staging).removeRecursively();
    QFile::remove(archiv);
    end();
    emit finished(tr("%1 is installed").arg(label));
}

// Ein Proton, das Steam mitgebracht hat, uebernehmen.
void Gaming::adoptSteamBuild(const QString& dir)
{
    if (m_busy) {
        return;
    }
    QString quelle;
    for (const QVariant& wert : std::as_const(m_steamBuilds)) {
        const QVariantMap eintrag = wert.toMap();
        if (eintrag.value(QStringLiteral("dir")).toString() == dir) {
            quelle = eintrag.value(QStringLiteral("path")).toString();
        }
    }
    if (quelle.isEmpty() || !QDir(quelle).exists()) {
        emit failed(tr("This build was not found"));
        return;
    }
    begin();
    m_progress = tr("Taking over %1…").arg(dir);
    emit changed();
    QDir().mkpath(directory());
    const QString ziel = directory() + QStringLiteral("/") + dir;
    QDir(ziel).removeRecursively();
    // Copy statt verschieben: Steam braucht seinen Ordner weiter.
    run(QStringLiteral("cp"), { QStringLiteral("-a"), quelle, ziel });
    end();
    if (QFileInfo::exists(ziel + QStringLiteral("/compatibilitytool.vdf"))) {
        emit finished(tr("%1 was taken over").arg(dir));
    } else {
        emit failed(tr("The build could not be taken over"));
    }
}

// ------------------------------------------------------------------ Updates --

void Gaming::checkUpdates()
{
    if (m_checking || m_busy) {
        return;
    }
    m_checking = true;
    emit changed();
    QHash<QString, QString> neueste;
    for (const Source& source : buildSources) {
        const QVariantList versionen = fetchVersions(QString::fromLatin1(source.repo), assetPatterns(QString::fromLatin1(source.id)));
        if (!versionen.isEmpty()) {
            neueste.insert(QString::fromLatin1(source.id),
                versionen.first().toMap().value(QStringLiteral("tag")).toString());
        }
    }
    QVariantList list;
    for (const QVariant& wert : std::as_const(m_tools)) {
        QVariantMap tool = wert.toMap();
        const QString source = tool.value(QStringLiteral("source")).toString();
        const QString version = tool.value(QStringLiteral("version")).toString();
        const QString latest = neueste.value(source);
        tool.insert(QStringLiteral("latest"), latest);
        tool.insert(QStringLiteral("update"),
            !latest.isEmpty() && !version.isEmpty() && !version.contains(latest, Qt::CaseInsensitive));
        list.append(tool);
    }
    m_tools = list;
    m_checking = false;
    emit changed();
    emit finished(tr("Looked for updates"));
}

// ------------------------------------------------------------------ Optionen --

void Gaming::readOptions()
{
    QSettings settings(QStringLiteral("mica"), QStringLiteral("gaming"));
    QVariantList list;
    for (const Switch& sw : switches) {
        QVariantMap eintrag;
        eintrag.insert(QStringLiteral("id"), QString::fromLatin1(sw.id));
        eintrag.insert(QStringLiteral("value"), QString::fromLatin1(sw.value));
        eintrag.insert(QStringLiteral("label"), QCoreApplication::translate("Gaming", sw.label));
        eintrag.insert(QStringLiteral("on"),
            settings.value(QStringLiteral("option/%1").arg(QString::fromLatin1(sw.id)), false).toBool());
        list.append(eintrag);
    }
    m_options = list;
}

void Gaming::setOption(const QString& id, bool on)
{
    QSettings settings(QStringLiteral("mica"), QStringLiteral("gaming"));
    settings.setValue(QStringLiteral("option/%1").arg(id), on);
    readOptions();
    emit changed();
}

QString Gaming::launchOptions() const
{
    QStringList werte;
    for (const QVariant& wert : std::as_const(m_options)) {
        const QVariantMap eintrag = wert.toMap();
        if (eintrag.value(QStringLiteral("on")).toBool()) {
            werte << QStringLiteral("%1=%2").arg(eintrag.value(QStringLiteral("id")).toString(),
                eintrag.value(QStringLiteral("value")).toString());
        }
    }
    QStringList teile;
    if (!werte.isEmpty()) {
        teile << werte.join(QLatin1Char(' '));
    }
    teile << QStringLiteral("%command%");
    return teile.join(QLatin1Char(' '));
}

void Gaming::copyLaunchOptions()
{
    QString text = launchOptions();
    text.remove(QStringLiteral(" %command%"));
    if (text.isEmpty()) {
        text = QStringLiteral("%command%");
    }
    QGuiApplication::clipboard()->setText(text);
    emit copied();
}

// ------------------------------------------------------------------ Remove --

void Gaming::removeTool(const QString& dir)
{
    if (m_busy) {
        return;
    }
    const QString path = directory() + QStringLiteral("/") + dir;
    if (!QDir(path).exists()) {
        return;
    }
    QDir(path).removeRecursively();
    refresh();
    emit finished(tr("The build was removed"));
}

void Gaming::setDefault(const QString& dir)
{
    QString name = dir;
    for (const QVariant& entry : std::as_const(m_tools)) {
        const QVariantMap tool = entry.toMap();
        if (tool.value(QStringLiteral("dir")).toString() == dir) {
            name = tool.value(QStringLiteral("name")).toString();
        }
    }
    if (writeDefault(name)) {
        refresh();
        emit finished(tr("%1 is now the default").arg(name));
    } else {
        emit failed(tr("The default could not be set (is Steam running?)"));
    }
}

// ------------------------------------------------------- MangoHud und Steam --

void Gaming::installSteam()
{
    if (m_busy) {
        return;
    }
    if (!m_manager.valid()) {
        emit failed(tr("Steam could not be installed"));
        return;
    }
    begin();
    runPrivileged(this, QStringList { m_manager.program } + m_manager.install(m_manager.steamPackages()),
        [this](int code, const QString&) {
            end();
            refresh();
            if (code == 0) {
                emit finished(tr("Steam was installed"));
            } else {
                emit failed(tr("Steam could not be installed"));
            }
        });
}

void Gaming::installMangoHud()
{
    if (m_busy) {
        return;
    }
    if (!m_manager.valid() || m_manager.mangoHudPackages().isEmpty()) {
        emit failed(tr("MangoHud could not be installed"));
        return;
    }
    begin();
    runPrivileged(this, QStringList { m_manager.program } + m_manager.install(m_manager.mangoHudPackages()),
        [this](int code, const QString&) {
            end();
            if (code == 0) {
                emit finished(tr("MangoHud was installed"));
            } else {
                emit failed(tr("MangoHud could not be installed"));
            }
        });
}

void Gaming::removeMangoHud()
{
    if (m_busy) {
        return;
    }
    begin();
    if (!m_manager.valid()) {
        emit failed(tr("MangoHud could not be removed"));
        return;
    }
    runPrivileged(this, QStringList { m_manager.program } + m_manager.remove(m_manager.mangoHudPackages()),
        [this](int code, const QString&) {
            end();
            if (code == 0) {
                emit finished(tr("MangoHud was removed"));
            } else {
                emit failed(tr("MangoHud could not be removed"));
            }
        });
}

// ------------------------------------------------------- Steam-Default --

void Gaming::readDefault()
{
    m_default.clear();
    QFile file(QDir::homePath() + QStringLiteral("/.steam/root/config/config.vdf"));
    if (!file.open(QIODevice::ReadOnly)) {
        return;
    }
    const QString text = QString::fromUtf8(file.readAll());
    const int mapping = text.indexOf(QStringLiteral("\"CompatToolMapping\""));
    if (mapping < 0) {
        return;
    }
    const int zero = text.indexOf(QStringLiteral("\"0\""), mapping);
    if (zero < 0) {
        return;
    }
    const QRegularExpression name(QStringLiteral("\"name\"\\s+\"([^\"]+)\""));
    const QRegularExpressionMatch found = name.match(text, zero);
    if (found.hasMatch()) {
        m_default = found.captured(1);
    }
}

bool Gaming::writeDefault(const QString& name)
{
    const QString path = QDir::homePath() + QStringLiteral("/.steam/root/config/config.vdf");
    QFile file(path);
    if (!file.open(QIODevice::ReadOnly)) {
        return false;
    }
    const QString text = QString::fromUtf8(file.readAll());
    file.close();
    QFile::copy(path, path + QStringLiteral(".mica-backup"));
    const QString entry = QStringLiteral("\"0\"\n\t\t\t\t{\n\t\t\t\t\t\"name\"\t\t\"%1\"\n\t\t\t\t\t\"config\"\t\"\"\n\t\t\t\t\t\"Priority\"\t\"250\"\n\t\t\t\t}").arg(name);
    QString result;
    const int mapping = text.indexOf(QStringLiteral("\"CompatToolMapping\""));
    if (mapping >= 0) {
        const int open = text.indexOf(u'{', mapping);
        const int close = text.indexOf(u'}', open);
        if (open < 0 || close < 0) {
            return false;
        }
        const QString inside = text.mid(open + 1, close - open - 1);
        const int zero = inside.indexOf(QStringLiteral("\"0\""));
        QString replaced = inside;
        if (zero >= 0) {
            const int zeroOpen = inside.indexOf(u'{', zero);
            const int zeroClose = inside.indexOf(u'}', zeroOpen);
            if (zeroOpen < 0 || zeroClose < 0) {
                return false;
            }
            replaced = inside.left(zero) + entry + inside.mid(zeroClose + 1);
        } else {
            replaced = QStringLiteral("\n\t\t\t\t") + entry + inside;
        }
        result = text.left(open + 1) + replaced + text.mid(close);
    } else {
        const int steam = text.indexOf(QStringLiteral("\"Steam\""));
        const int open = steam < 0 ? -1 : text.indexOf(u'{', steam);
        if (open < 0) {
            return false;
        }
        const QString block = QStringLiteral("\n\t\t\t\"CompatToolMapping\"\n\t\t\t{\n\t\t\t\t%1\n\t\t\t}").arg(entry);
        result = text.left(open + 1) + block + text.mid(open + 1);
    }
    if (result.count(u'{') != result.count(u'}')) {
        return false;
    }
    QFile out(path);
    if (!out.open(QIODevice::WriteOnly | QIODevice::Truncate)) {
        return false;
    }
    out.write(result.toUtf8());
    m_default = name;
    return true;
}

void Gaming::begin()
{
    m_busy = true;
    emit changed();
}

void Gaming::end()
{
    m_busy = false;
    m_progress.clear();
    m_process = nullptr;
    refresh();
}
