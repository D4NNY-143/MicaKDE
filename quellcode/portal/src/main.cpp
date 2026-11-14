// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

// mica-portal: Mica's file dialogs for other applications.
//
// It is the file-chooser backend of the session: session/mica-portals.conf
// says `org.freedesktop.impl.portal.FileChooser=mica`, so an app that asks
// the desktop for a file or a folder — a GTK app, a browser, a Flatpak — gets
// Mica's own picker instead of a foreign, light dialog. The window is exactly
// the one on the command line:
//
//   mica-files --pick-folder  <where>            a folder
//   mica-files --pick-file    <where>            a file
//   mica-files --pick-save    <where> --name N   a name to write
//
// and its answer is one line on the standard output (nothing, exit 1, when
// the user gives up). This service only carries the request there and the
// answer back as a "file://" URI — the same dialog, one program's worth of
// code, for every app on the desktop.
//
// D-Bus: it owns org.freedesktop.impl.portal.desktop.mica, started on demand
// through its .service file, and serves org.freedesktop.impl.portal.FileChooser
// at /org/freedesktop/portal/desktop. The interface is the portal's backend
// API (response 0 chosen, 1 cancelled — see
// /usr/share/dbus-1/interfaces/org.freedesktop.impl.portal.FileChooser.xml).

#include <QCoreApplication>
#include <QDBusConnection>
#include <QDBusArgument>
#include <QDBusMessage>
#include <QDBusObjectPath>
#include <QDBusVariant>
#include <QDBusVirtualObject>
#include <QDir>
#include <QFileInfo>
#include <QProcess>
#include <QStandardPaths>
#include <QUrl>
#include <QVariantMap>

namespace {

// The picker: beside this executable (a normal installation) or on PATH.
QString pickerExecutable()
{
    const QString sibling = QFileInfo(QCoreApplication::applicationFilePath()).dir()
        .absoluteFilePath(QStringLiteral("../bin/mica-files"));
    if (QFileInfo::exists(sibling)) {
        return sibling;
    }
    return QStandardPaths::findExecutable(QStringLiteral("mica-files"));
}

// What an option holds: inside the portal's "a{sv}" every value is wrapped in
// a variant, and Qt hands the wrapper over — unwrap it before asking what it
// is, or every option reads as false and empty.
QVariant optionValue(const QVariantMap& options, const QString& key)
{
    QVariant value = options.value(key);
    // Inside the portal's "a{sv}" a value arrives wrapped in a variant — but
    // not always, and asking Qt to unwrap something that isn't wrapped hands
    // back an empty value. So: unwrap only when the wrapper really holds
    // something, and keep the value as it came otherwise.
    if (value.canConvert<QDBusVariant>()) {
        const QVariant inner = value.value<QDBusVariant>().variant();
        if (inner.isValid() && inner.metaType().id() != QMetaType::UnknownType) {
            value = inner;
        }
    }
    return value;
}

// A portal "ay" option: a path as a null-terminated byte array.
QString optionPath(const QVariant& value)
{
    const QByteArray bytes = value.toByteArray();
    const int end = bytes.indexOf('\0');
    return QString::fromUtf8(end < 0 ? bytes : bytes.left(end));
}

// The portal's backend interface, as the frontend introspects it (the same
// methods and types as
// /usr/share/dbus-1/interfaces/org.freedesktop.impl.portal.FileChooser.xml).
const char* const fileChooserInterface = R"XML(
<node>
  <interface name="org.freedesktop.impl.portal.FileChooser">
    <property name="version" type="u" access="read"/>
    <method name="OpenFile">
      <arg type="o" name="handle" direction="in"/>
      <arg type="s" name="app_id" direction="in"/>
      <arg type="s" name="parent_window" direction="in"/>
      <arg type="s" name="title" direction="in"/>
      <arg type="a{sv}" name="options" direction="in"/>
      <arg type="u" name="response" direction="out"/>
      <arg type="a{sv}" name="results" direction="out"/>
    </method>
    <method name="SaveFile">
      <arg type="o" name="handle" direction="in"/>
      <arg type="s" name="app_id" direction="in"/>
      <arg type="s" name="parent_window" direction="in"/>
      <arg type="s" name="title" direction="in"/>
      <arg type="a{sv}" name="options" direction="in"/>
      <arg type="u" name="response" direction="out"/>
      <arg type="a{sv}" name="results" direction="out"/>
    </method>
    <method name="SaveFiles">
      <arg type="o" name="handle" direction="in"/>
      <arg type="s" name="app_id" direction="in"/>
      <arg type="s" name="parent_window" direction="in"/>
      <arg type="s" name="title" direction="in"/>
      <arg type="a{sv}" name="options" direction="in"/>
      <arg type="u" name="response" direction="out"/>
      <arg type="a{sv}" name="results" direction="out"/>
    </method>
  </interface>
</node>)XML";

// A virtual object: the portal's methods answer with *two* values (response
// and results), and Qt's slots can only return one — so the reply is put
// together here, by hand.
class FileChooser : public QDBusVirtualObject {
    Q_OBJECT

public:
    explicit FileChooser(QObject* parent = nullptr)
        : QDBusVirtualObject(parent)
    {
    }

    QString introspect(const QString& path) const override
    {
        Q_UNUSED(path);
        return QString::fromLatin1(fileChooserInterface);
    }

    bool handleMessage(const QDBusMessage& message, const QDBusConnection& connection) override
    {
        // The frontend asks for the version before it calls anything.
        if (message.interface() == QLatin1String("org.freedesktop.DBus.Properties")
            && message.member() == QLatin1String("Get")
            && message.arguments().value(1).toString() == QLatin1String("version")) {
            connection.send(message.createReply(QVariantList { QVariant::fromValue(QDBusVariant(uint(1))) }));
            return true;
        }
        if (message.interface() != QLatin1String("org.freedesktop.impl.portal.FileChooser")) {
            return false;
        }
        const QVariantList args = message.arguments();
        if (args.size() < 5) {
            return false;
        }
        const QString title = args.at(3).toString();
        // The vardict of an incoming call: Qt hands it over as a map, but a
        // call that wasn't declared anywhere (a virtual object has no slots to
        // match) arrives as the raw D-Bus argument. Read both.
        QVariantMap options;
        const QVariant optionsArgument = args.at(4);
        if (optionsArgument.metaType().id() == qMetaTypeId<QDBusArgument>()) {
            options = qdbus_cast<QVariantMap>(optionsArgument.value<QDBusArgument>());
        } else {
            options = optionsArgument.toMap();
        }
        if (qEnvironmentVariableIsSet("MICA_PORTAL_DEBUG")) {
            QStringList types;
            for (const QVariant& argument : args) {
                types << argument.metaType().name();
            }
            qWarning("mica-portal: args [%s], %d option(s)",
                qUtf8Printable(types.join(u", ")), int(options.size()));
            for (auto it = options.cbegin(); it != options.cend(); ++it) {
                qWarning("mica-portal: option %s = \"%s\" (%s)",
                    qUtf8Printable(it.key()), qUtf8Printable(it.value().toString()),
                    it.value().metaType().name());
            }
        }
        QVariantMap results;
        uint response = 2;
        if (message.member() == QLatin1String("OpenFile")) {
            // A folder, or one file: "directory" (b) is what a folder choice
            // passes. "multiple" is answered with the one file chosen.
            response = open(optionValue(options, QStringLiteral("directory")).toBool()
                    ? QStringLiteral("folder") : QStringLiteral("file"), title, options, results);
        } else if (message.member() == QLatin1String("SaveFile")) {
            response = open(QStringLiteral("save"), title, options, results);
        } else if (message.member() == QLatin1String("SaveFiles")) {
            // "Save these names here": the folder is chosen, the names come
            // from the app, so the answer is the folder with each name in it.
            QStringList names;
            for (const QVariant& file : optionValue(options, QStringLiteral("files")).toList()) {
                const QString name = optionPath(file);
                if (!name.isEmpty()) {
                    names.append(name);
                }
            }
            response = open(QStringLiteral("folder"), title, options, results);
            if (response == 0 && !names.isEmpty()) {
                const QString folder = QUrl(results.value(QStringLiteral("uris")).toStringList()
                        .value(0)).toLocalFile();
                QStringList uris;
                for (const QString& name : names) {
                    uris.append(QUrl::fromLocalFile(folder + u'/' + name).toString());
                }
                results.insert(QStringLiteral("uris"), uris);
            }
        } else {
            return false;
        }
        connection.send(message.createReply(QVariantList { QVariant::fromValue(response), results }));
        return true;
    }

private:
    uint open(const QString& mode, const QString& title, const QVariantMap& options, QVariantMap& results)
    {
        const QString picker = pickerExecutable();
        if (picker.isEmpty()) {
            qWarning("mica-portal: no mica-files to show the dialog");
            return 2;
        }
        QStringList arguments { QStringLiteral("--pick-") + mode };
        // Where to start: what the app suggested (its file, its folder), else
        // the home directory.
        const QString file = optionPath(optionValue(options, QStringLiteral("current_file")));
        QString start = optionPath(optionValue(options, QStringLiteral("current_folder")));
        if (start.isEmpty() && !file.isEmpty()) {
            start = QFileInfo(file).absolutePath();
        }
        if (start.isEmpty()) {
            start = QDir::homePath();
        }
        arguments.append(start);
        if (mode == QLatin1String("save")) {
            QString name = optionValue(options, QStringLiteral("current_name")).toString();
            if (name.isEmpty() && !file.isEmpty()) {
                name = QFileInfo(file).fileName();
            }
            if (!name.isEmpty()) {
                arguments << QStringLiteral("--name") << name;
            }
        }
        const QString accept = optionValue(options, QStringLiteral("accept_label")).toString();
        if (!accept.isEmpty()) {
            // Mnemonics are for the app's own toolkit; Mica's button shows
            // the word.
            arguments << QStringLiteral("--label") << QString(accept).remove(u'&').trimmed();
        }
        if (!title.isEmpty()) {
            arguments << QStringLiteral("--title") << title;
        }

        if (qEnvironmentVariableIsSet("MICA_PORTAL_DEBUG")) {
            qWarning("mica-portal: %s -> %s %s", qUtf8Printable(mode), qUtf8Printable(picker),
                qUtf8Printable(arguments.join(u' ')));
        }
        QProcess process;
        process.start(picker, arguments);
        if (!process.waitForStarted(5000)) {
            qWarning("mica-portal: could not start the picker");
            return 2;
        }
        // The user may take their time; the frontend waits with us.
        if (!process.waitForFinished(-1)) {
            process.kill();
            process.waitForFinished(2000);
            return 2;
        }
        const QString chosen = QString::fromUtf8(process.readAllStandardOutput()).trimmed();
        if (process.exitStatus() != QProcess::NormalExit || process.exitCode() != 0 || chosen.isEmpty()) {
            return 1; // the user gave up (the picker exits with 1)
        }
        const QString absolute = QFileInfo(chosen).absoluteFilePath();
        if (mode == QLatin1String("save")) {
            // The name may need a folder to live in.
            QDir().mkpath(QFileInfo(absolute).absolutePath());
        }
        results.insert(QStringLiteral("uris"),
            QStringList { QUrl::fromLocalFile(absolute).toString() });
        return 0;
    }
};

} // namespace

int main(int argc, char** argv)
{
    QCoreApplication app(argc, argv);
    QCoreApplication::setApplicationName(QStringLiteral("mica-portal"));
    QCoreApplication::setOrganizationName(QStringLiteral("Mica"));

    QDBusConnection bus = QDBusConnection::sessionBus();
    if (!bus.isConnected()) {
        qWarning("mica-portal: no session bus");
        return 1;
    }
    // Started on demand: whoever asks first gets this process, and the name
    // keeps every later request here.
    if (!bus.registerService(QStringLiteral("org.freedesktop.impl.portal.desktop.mica"))) {
        qWarning("mica-portal: the portal name is already taken");
        return 1;
    }
    FileChooser chooser;
    if (!bus.registerVirtualObject(QStringLiteral("/org/freedesktop/portal/desktop"), &chooser,
            QDBusConnection::VirtualObjectRegisterOption::SingleNode)) {
        qWarning("mica-portal: could not export the file chooser");
        return 1;
    }
    return app.exec();
}

#include "main.moc"
