// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

// Settings' own QML pieces under Qt Quick Test (the tst_*.qml files next to
// this one), as Mica.Controls' runner does, plus a fake Mica.Bluetooth
// (common/bluetooth/tests/FakeBluetooth.qml) for the Bluetooth page's
// pieces and a fake Mica.Updates (common/updates/tests/FakeUpdates.qml) for
// the Updates page's. A private mica.conf sets the durations three times Mica's; with
// MICA_TEST_ANIMATION_EFFECTS=no it turns animation effects off (two ctest
// entries).

#include "controls.h"
#include "quicktest.h"

#include <QAccessible>
#include <QQmlEngine>
#include <QtQml/qqmlextensionplugin.h>

Q_IMPORT_QML_PLUGIN(Mica_ControlsPlugin)
Q_IMPORT_QML_PLUGIN(Mica_Bluetooth_UiPlugin)

class Setup : public QObject {
    Q_OBJECT

public slots:
    void qmlEngineAvailable(QQmlEngine* engine)
    {
        // Controls set their accessible role and state only once a screen
        // reader is there.
        QAccessible::setActive(true);
        mica::controls::install(*engine, Appearance::Mode::Apps);
        qmlRegisterSingletonType(QUrl::fromLocalFile(QStringLiteral(FAKE_BLUETOOTH)), "Mica.Bluetooth", 1, 0,
            "Bluetooth");
        qmlRegisterSingletonType(QUrl::fromLocalFile(QStringLiteral(FAKE_UPDATES)), "Mica.Updates", 1, 0, "Updates");
    }
};

int main(int argc, char** argv)
{
    Setup setup;
    return mica::test::quickTestMain(argc, argv, "settings", QUICK_TEST_SOURCE_DIR, &setup);
}

#include "settings_test.moc"
