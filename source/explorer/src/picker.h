// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QObject>
#include <QString>

// "Select a folder" (or a file), like Windows 11's picker: File Explorer in a
// mode where only folders can be chosen, with the folder's name and the two
// buttons at the bottom. Another app starts it as
//
//   mica-files --pick-folder [where]
//   mica-files --pick-file [where]
//   mica-files --pick-save [where] [--name suggested]
//
// and reads the chosen path from its standard output, one line; a cancelled
// picker prints nothing and exits with 1. That is Mica's file-dialog
// template: no portal in the app, one process, one line. `--title` and
// `--label` let the caller (the portal backend) put its own words on the
// window and its accept button. `--pick-save` asks for a name to write: the
// field is editable and pre-filled with `--name`.
class Picker : public QObject {
    Q_OBJECT
    // "": not a picker. "folder", "file" or "save": what may be chosen.
    Q_PROPERTY(QString mode READ mode CONSTANT)
    // What the caller calls it ("Importieren", "Ordner wählen"): its own
    // words, when it has them.
    Q_PROPERTY(QString title READ title CONSTANT)
    // The suggested name of a new file (`--name`).
    Q_PROPERTY(QString suggestedName READ suggestedName CONSTANT)
    Q_PROPERTY(QString windowTitle READ windowTitle CONSTANT)
    Q_PROPERTY(QString fieldLabel READ fieldLabel CONSTANT)
    Q_PROPERTY(QString acceptLabel READ acceptLabel CONSTANT)

public:
    Picker(const QString& mode, const QString& title, const QString& label,
        const QString& name, QObject* parent = nullptr);

    QString mode() const { return m_mode; }
    QString title() const { return m_title; }
    QString suggestedName() const { return m_name; }
    QString windowTitle() const;
    QString fieldLabel() const;
    QString acceptLabel() const;

    // The answer: the file for a file picker, the folder for a folder picker.
    Q_INVOKABLE void accept(const QString& path) const;
    Q_INVOKABLE void cancel() const;

private:
    QString m_mode;
    QString m_title;
    QString m_label;
    QString m_name;
};
