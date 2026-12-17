// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#include "greeter.h"

#include <QGuiApplication>
#include <QQmlApplicationEngine>
#include <QQmlContext>

int main(int argc, char* argv[])
{
    QGuiApplication app(argc, argv);
    QGuiApplication::setApplicationName(QStringLiteral("mica-greeter"));
    QGuiApplication::setOrganizationName(QStringLiteral("Mica"));

    QQmlApplicationEngine engine;
    Greeter greeter;
    engine.rootContext()->setContextProperty(QStringLiteral("Greeter"), &greeter);
    engine.loadFromModule("Mica.Greeter", "Main");
    if (engine.rootObjects().isEmpty()) {
        return 1;
    }
    return app.exec();
}
