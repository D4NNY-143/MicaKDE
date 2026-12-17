// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#include "picker.h"

#include <QCoreApplication>
#include <QFileInfo>
#include <QTextStream>

Picker::Picker(const QString& mode, const QString& title, const QString& label,
    const QString& name, QObject* parent)
    : QObject(parent)
    , m_mode(mode.isEmpty() ? QString() : mode) // "", "folder", "file" or "save"
    , m_title(title.left(200))
    , m_label(label.left(60))
    , m_name(name.left(200))
{
}

QString Picker::windowTitle() const
{
    if (!m_title.isEmpty()) {
        return m_title; // the caller's own words
    }
    if (m_mode == QLatin1String("file")) {
        return QCoreApplication::translate("Files", "Select a file");
    }
    if (m_mode == QLatin1String("save")) {
        return QCoreApplication::translate("Files", "Save as");
    }
    return QCoreApplication::translate("Files", "Select a folder");
}

QString Picker::fieldLabel() const
{
    if (m_mode == QLatin1String("file")) {
        return QCoreApplication::translate("Files", "File:");
    }
    if (m_mode == QLatin1String("save")) {
        return QCoreApplication::translate("Files", "File name:");
    }
    return QCoreApplication::translate("Files", "Folder:");
}

QString Picker::acceptLabel() const
{
    if (!m_label.isEmpty()) {
        return m_label; // the caller's own words ("Importieren", "Öffnen")
    }
    if (m_mode == QLatin1String("file")) {
        return QCoreApplication::translate("Files", "Open");
    }
    if (m_mode == QLatin1String("save")) {
        return QCoreApplication::translate("Files", "Save");
    }
    return QCoreApplication::translate("Files", "Select folder");
}

void Picker::accept(const QString& path) const
{
    if (path.isEmpty()) {
        cancel();
        return;
    }
    QTextStream out(stdout);
    out << QFileInfo(path).absoluteFilePath() << Qt::endl;
    out.flush();
    QCoreApplication::exit(0);
}

void Picker::cancel() const
{
    QCoreApplication::exit(1);
}
