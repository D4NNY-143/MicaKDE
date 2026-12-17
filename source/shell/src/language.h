// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#pragma once

// Mica's interface language: French, Spanish, German, Italian or English.
//
// It's chosen in Settings > Time & language > Language, key language= of
// ~/.config/mica/mica.conf: "de", "it", "fr", "es", "en" or nothing (like the
// system: German if the system is German, Italian if it is Italian, French if
// it is French, Spanish if it is Spanish, English otherwise). Strings in the
// code are in English; the others are Qt translations (i18n/*_de.ts,
// i18n/*_it.ts, i18n/*_fr.ts, i18n/*_es.ts, compiled into the executable). The
// default locale changes with the language: dates, months and days follow the
// choice.
//
// Every app watches mica.conf: when the language changes, the translation is
// reloaded and `changed` retranslates the interface (QQmlEngine::retranslate),
// without restarting anything.

#include <QCoreApplication>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QFileSystemWatcher>
#include <QLocale>
#include <QStandardPaths>
#include <QString>
#include <QTranslator>

#include <functional>

namespace mica::language {

inline QString configPath()
{
    return QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation) + QStringLiteral("/mica/mica.conf");
}

// The choice in mica.conf: "de", "it", "fr", "es", "en", or empty (like the
// system).
inline QString configured()
{
    QFile file(configPath());
    if (!file.open(QIODevice::ReadOnly | QIODevice::Text)) {
        return {};
    }
    QString value;
    while (!file.atEnd()) {
        const QString line = QString::fromUtf8(file.readLine()).trimmed();
        // "lingua=" is the old name (compositor/src/legacy_names.c).
        if (line.startsWith(QLatin1String("language="))) {
            value = line.mid(9).trimmed();
        } else if (line.startsWith(QLatin1String("lingua="))) {
            value = line.mid(7).trimmed();
        }
    }
    return value == QLatin1String("it") || value == QLatin1String("en") || value == QLatin1String("de")
        || value == QLatin1String("fr") || value == QLatin1String("es")
        ? value : QString();
}

// The language to use: "de", "it", "fr", "es" or "en".
inline QString effective()
{
    const QString chosen = configured();
    if (!chosen.isEmpty()) {
        return chosen;
    }
    switch (QLocale::system().language()) {
    case QLocale::German:
        return QStringLiteral("de");
    case QLocale::Italian:
        return QStringLiteral("it");
    case QLocale::French:
        return QStringLiteral("fr");
    case QLocale::Spanish:
        return QStringLiteral("es");
    default:
        return QStringLiteral("en");
    }
}

// Loads translation `name` (the :/i18n/<name>_de.qm, <name>_it.qm,
// <name>_fr.qm and <name>_es.qm resources) and keeps it in line with
// mica.conf. Call once, after creating the app.
inline void install(const QString& name, std::function<void()> changed = {})
{
    struct State {
        QString name;
        std::function<void()> changed;
        QTranslator* translator = nullptr;
        QString current;
    };
    auto* state = new State { name, std::move(changed), nullptr, {} };
    auto apply = [state] {
        const QString lang = effective();
        if (lang == state->current) {
            return;
        }
        const bool first = state->current.isEmpty();
        state->current = lang;
        if (state->translator) {
            QCoreApplication::removeTranslator(state->translator);
            delete state->translator;
            state->translator = nullptr;
        }
        const QLocale::Territory territory = QLocale::system().territory();
        const QLocale::Language native = lang == QLatin1String("de") ? QLocale::German
            : lang == QLatin1String("it") ? QLocale::Italian
            : lang == QLatin1String("fr") ? QLocale::French
            : lang == QLatin1String("es") ? QLocale::Spanish : QLocale::English;
        QLocale::setDefault(QLocale(native, territory));
        if (lang != QLatin1String("en")) {
            state->translator = new QTranslator(QCoreApplication::instance());
            if (state->translator->load(QStringLiteral(":/i18n/%1_%2.qm").arg(state->name, lang))) {
                QCoreApplication::installTranslator(state->translator);
            }
        }
        if (!first && state->changed) {
            state->changed();
        }
    };
    apply();

    // mica.conf is replaced with a rename: the directory is watched too, and
    // the file is added again every time it reappears.
    auto* watcher = new QFileSystemWatcher(QCoreApplication::instance());
    const QString path = configPath();
    const QString directory = QFileInfo(path).absolutePath();
    QDir().mkpath(directory);
    watcher->addPath(directory);
    if (QFile::exists(path)) {
        watcher->addPath(path);
    }
    auto refresh = [watcher, path, apply] {
        if (QFile::exists(path) && !watcher->files().contains(path)) {
            watcher->addPath(path);
        }
        apply();
    };
    QObject::connect(watcher, &QFileSystemWatcher::directoryChanged, watcher, refresh);
    QObject::connect(watcher, &QFileSystemWatcher::fileChanged, watcher, refresh);
}

} // namespace mica::language
