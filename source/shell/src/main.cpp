// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

// mica-shell: Mica's taskbar and Start menu.
//
// Every shell piece is a "layer-shell" window: the compositor knows it's part
// of the desktop (not an app), keeps it above or below the windows and
// reserves space for it on the output.

#include "accessibility.h"
#include "appmodel.h"
#include "audio.h"
#include "audioapps.h"
#include "bluetooth/bluetooth.h"
#include "bluetoothprompts.h"
#include "brightness.h"
#include "clipboard.h"
#include "config.h"
#include "controls.h"
#include "desktopmodel.h"
#include "fileactions.h"
#include "fileproperties.h"
#include "filethumbnails.h"
#include "foreigntoplevels.h"
#include "iconprovider.h"
#include "jumplists.h"
#include "language.h"
#include "levelmeter.h"
#include "mediakeys.h"
#include "mica.h"
#include "network.h"
#include "notifications.h"
#include "servicemenus.h"
#include "shellcontroller.h"
#include "snip.h"
#include "soundkeys.h"
#include "systemactions.h"
#include "systemstatus.h"
#include "taskbarmodel.h"
#include "transfermonitor.h"
#include "tray.h"
#include "wallpaperprovider.h"
#include "screenwindows.h"
#include "../../common/primaryoutput.h"
#include "workspaces.h"
#include "windowcapture.h"

#include <LayerShellQt/Window>

#include <QCoreApplication>
#include <QFontDatabase>
#include <QGuiApplication>
#include <QIcon>
#include <QMouseEvent>
#include <QQmlApplicationEngine>
#include <QQmlContext>
#include <QQmlEngine>
#include <QQuickWindow>
#include <QPointer>
#include <QScreen>
#include <QTimer>
#include <QtDebug>
#include <QtQml/QQmlExtensionPlugin>

#include <cstdio>
#include <memory>

Q_IMPORT_QML_PLUGIN(Mica_ControlsPlugin)
Q_IMPORT_QML_PLUGIN(Mica_Bluetooth_UiPlugin)

namespace {

using LayerWindow = LayerShellQt::Window;

// Opt-in diagnostics for the real functional test: observe the event *before*
// Qt Quick maps it into MouseArea coordinates. Never adjust or consume input.
class SelectionInputTrace : public QObject {
public:
    explicit SelectionInputTrace(QQuickWindow* window) : QObject(window), m_window(window) {}

protected:
    bool eventFilter(QObject* watched, QEvent* event) override
    {
        if (watched == m_window && (event->type() == QEvent::MouseButtonPress
                || event->type() == QEvent::MouseButtonRelease || event->type() == QEvent::MouseMove)) {
            const auto* mouse = static_cast<QMouseEvent*>(event);
            if (mouse->button() == Qt::LeftButton || (mouse->buttons() & Qt::LeftButton)) {
                const QPointF local = mouse->position();
                const QPointF global = mouse->globalPosition();
                const QString screenName = m_window->screen() ? m_window->screen()->name() : QStringLiteral("none");
                qInfo("MICA_SELECTION qt event=%d screen=%s local=%.8f,%.8f global=%.8f,%.8f "
                      "window=%dx%d effectiveDpr=%.8f",
                      int(event->type()), qPrintable(screenName), local.x(), local.y(), global.x(), global.y(),
                      m_window->width(), m_window->height(), m_window->effectiveDevicePixelRatio());
            }
        }
        return QObject::eventFilter(watched, event);
    }

private:
    QQuickWindow* m_window;
};

void releaseHiddenPanel(QQuickWindow* window)
{
    // Qt can retain the wl_surface and its EGL buffers after hide(). A new
    // layer role then shares that native surface with the previous rendering
    // cycle. Use a fresh surface on reopen, including its configure handshake.
    // Keep the QML window, models and LayerShellQt settings intact.
    QObject::connect(window, &QWindow::visibleChanged, window, [window](bool visible) {
        if (!visible) {
            QTimer::singleShot(0, window, [window] {
                if (!window->isVisible()) {
                    window->destroy();
                }
            });
        }
    });
}

void setupTaskbar(QQuickWindow* window, QScreen* screen)
{
    LayerWindow* layer = LayerWindow::get(window);
    layer->setScreen(screen); // one per output (ScreenWindows)
    layer->setScope(QStringLiteral("mica-taskbar"));
    layer->setLayer(LayerWindow::LayerTop);
    layer->setAnchors(LayerWindow::Anchors(LayerWindow::AnchorBottom) | LayerWindow::AnchorLeft
        | LayerWindow::AnchorRight);
    layer->setExclusiveZone(window->height()); // maximized windows don't cover it
    layer->setKeyboardInteractivity(LayerWindow::KeyboardInteractivityNone);
}

void setupWallpaper(QQuickWindow* window, QScreen* screen)
{
    LayerWindow* layer = LayerWindow::get(window);
    layer->setScreen(screen); // this very output, not the one the compositor would choose
    layer->setScope(QStringLiteral("mica-wallpaper"));
    layer->setLayer(LayerWindow::LayerBackground);
    layer->setAnchors(LayerWindow::Anchors(LayerWindow::AnchorTop) | LayerWindow::AnchorBottom
        | LayerWindow::AnchorLeft | LayerWindow::AnchorRight);
    layer->setExclusiveZone(-1); // the whole output, also below the taskbar
    // Desktop icons take the keyboard when clicked (F2, Del, Ctrl+C...).
    layer->setKeyboardInteractivity(LayerWindow::KeyboardInteractivityOnDemand);
    if (qEnvironmentVariableIsSet("MICA_DEBUG_SELECTION")) {
        window->setProperty("selectionTraceEnabled", true);
        window->installEventFilter(new SelectionInputTrace(window));
    }
}

// The shell's other windows: one each, made layer-shell surfaces by
// loadPanel. Anchored at no edge, the compositor centers a window; an
// exclusive zone of -1 covers the whole output, also below the taskbar, and 0
// keeps out of the space the taskbar reserved.
struct Panel {
    const char* qml; // the component in Mica.Shell
    const char* scope;
    LayerWindow::Layer layer;
    LayerWindow::Anchors anchors;
    int exclusiveZone;
    LayerWindow::KeyboardInteractivity keyboard;
    QMargins margins = {};
    bool clickThrough = false; // neither clicks nor keyboard
};

constexpr LayerWindow::Anchors centered;
constexpr LayerWindow::Anchors bottom(LayerWindow::AnchorBottom);
constexpr LayerWindow::Anchors bottomLeft = bottom | LayerWindow::AnchorLeft;
constexpr LayerWindow::Anchors bottomRight = bottom | LayerWindow::AnchorRight;
constexpr LayerWindow::Anchors fill = bottom | LayerWindow::AnchorTop | LayerWindow::AnchorLeft | LayerWindow::AnchorRight;
constexpr auto layerTop = LayerWindow::LayerTop;
constexpr auto layerOverlay = LayerWindow::LayerOverlay;
constexpr auto keysNone = LayerWindow::KeyboardInteractivityNone;
constexpr auto keysOnDemand = LayerWindow::KeyboardInteractivityOnDemand;
constexpr auto keysExclusive = LayerWindow::KeyboardInteractivityExclusive;

const Panel panels[] = {
    // Above the taskbar, which reserved its space: the window touches it, so
    // the rising panel is cut there and seems to come out from behind it,
    // like on Windows 11. Centered or at the left: placeStartMenu.
    { "StartMenu", "mica-start-menu", layerTop, bottom, 0, keysOnDemand },
    // Fullscreen and transparent, the panel in the center. The keyboard stays
    // with the compositor, which handles Alt+Tab.
    { "Switcher", "mica-switcher", layerOverlay, fill, -1, keysNone },
    { "NotificationPopups", "mica-notifications", layerOverlay, bottomRight, 0, keysNone },
    // Right-click menus: the whole output, transparent, above everything; a
    // click outside closes them. Arrows, Enter and Esc.
    { "ContextMenu", "mica-context-menu", layerOverlay, fill, -1, keysOnDemand },
    // "Run", at the bottom left above the taskbar, like in Windows; the
    // window touches both, the dialog rests 12 units from them.
    { "RunDialog", "mica-run", layerTop, bottomLeft, 0, keysOnDemand },
    // Questions such as "Empty Recycle Bin", and what to share on screen.
    { "ConfirmDialog", "mica-confirm", layerOverlay, centered, 0, keysOnDemand },
    { "SourceChooser", "mica-share", layerOverlay, centered, 0, keysOnDemand },
    // The Bluetooth agent's questions (docs/bluetooth.md §9.3).
    { "BluetoothDialog", "mica-bluetooth-question", layerOverlay, centered, 0, keysOnDemand },
    { "PropertiesDialog", "mica-properties", layerTop, centered, 0, keysOnDemand },
    // The progress of a file operation that takes a while, in a window of its
    // own ("N actions in progress"), like Windows 11 — never a notification.
    { "FileOperations", "mica-file-operations", layerTop, centered, 0, keysOnDemand },
    { "QuickSettings", "mica-quick-settings", layerTop, bottomRight, 0, keysOnDemand },
    { "NotificationCenter", "mica-notification-center", layerTop, bottomRight, 0, keysOnDemand },
    // All the space above the taskbar, which stays visible and clickable,
    // like in Windows.
    { "TaskView", "mica-task-view", layerTop, fill, 0, keysExclusive },
    // The desktop's name in the center of the output.
    { "DesktopOsd", "mica-desktop-osd", layerOverlay, centered, -1, keysNone, {}, true },
    // The volume: above fullscreen windows too, like Windows 11. It takes the
    // mouse (drag, mute, wheel). The window touches the taskbar, the pill
    // rests 12 units above it.
    { "VolumeOsd", "mica-volume-osd", layerOverlay, bottom, 0, keysNone },
    // The whole output, transparent: a click outside the panel closes it.
    // The keyboard for Win+Z.
    { "SnapLayouts", "mica-snap-layouts", layerOverlay, fill, -1, keysOnDemand },
    // The output's usable area, so the spaces in twelfths match the windows'.
    { "SnapAssist", "mica-snap-assist", layerTop, fill, 0, keysExclusive },
    // The distance from the left edge is decided by the button
    // (ShellController::placeAtLeft).
    { "TaskbarPreview", "mica-taskbar-preview", layerTop, bottomLeft, 0, keysNone },
    // Above the taskbar too, placed the same way; the mouse goes through.
    { "TaskbarTooltip", "mica-taskbar-tooltip", layerTop, bottomLeft, 0, keysNone, {}, true },
    // The notification area's hidden icons, above the taskbar's chevron.
    { "TrayOverflow", "mica-tray-overflow", layerTop, bottomLeft, 0, keysNone },
    { "FileDialogs", "mica-file-dialogs", layerTop, centered, 0, keysOnDemand },
    { "ClipboardPanel", "mica-clipboard", layerTop, bottomRight, 0, keysOnDemand },
};

// QML windows start invisible: they become layer-shell surfaces BEFORE
// they're shown.
QQuickWindow* loadPanel(QQmlApplicationEngine& engine, const Panel& panel)
{
    const qsizetype loaded = engine.rootObjects().size();
    engine.loadFromModule("Mica.Shell", panel.qml);
    if (engine.rootObjects().size() == loaded) {
        return nullptr;
    }
    auto* window = qobject_cast<QQuickWindow*>(engine.rootObjects().last());
    if (!window) {
        return nullptr;
    }
    LayerWindow* layer = LayerWindow::get(window);
    layer->setScope(QString::fromLatin1(panel.scope));
    layer->setLayer(panel.layer);
    layer->setAnchors(panel.anchors);
    layer->setExclusiveZone(panel.exclusiveZone);
    layer->setMargins(panel.margins);
    layer->setKeyboardInteractivity(panel.keyboard);
    if (panel.clickThrough) {
        window->setFlag(Qt::WindowTransparentForInput);
    }
    // Panels come and go: a hidden one gives its surface back. The taskbar
    // and the wallpapers (ScreenWindows) stay mapped all session.
    releaseHiddenPanel(window);
    return window;
}

// With the taskbar aligned left, Start opens at the bottom left: its window
// touches the output's edge, and the panel rests 12 units from it
// (StartMenu.qml's `atLeft`).
void placeStartMenu(QQuickWindow* window, const QString& alignment)
{
    LayerWindow* layer = LayerWindow::get(window);
    const bool left = alignment == QLatin1String("left");
    layer->setAnchors(left ? bottomLeft : bottom);
    window->setProperty("atLeft", left);
}

} // namespace

int main(int argc, char* argv[])
{
    // "mica-shell --choose-source": the chooser xdg-desktop-portal-wlr
    // launches when an app wants to share the screen. It asks the already open
    // shell, which shows the choice, and prints the answer for the portal.
    if (argc > 1 && QByteArray(argv[1]) == "--choose-source") {
        QCoreApplication app(argc, argv);
        const QByteArray answer = ShellController::askRunningInstance("choose-source");
        if (!answer.isEmpty()) {
            std::printf("%s\n", answer.constData());
        }
        return 0;
    }

    // Text with FreeType and font hinting, like Plasma and Windows: crisper
    // than Qt Quick's default text (distance fields, no hinting), on the
    // output's real pixels even at fractional scales.
    if (qEnvironmentVariableIsEmpty("QT_QUICK_DEFAULT_TEXT_RENDER_TYPE")) {
        QQuickWindow::setTextRenderType(QQuickWindow::NativeTextRendering);
    }
    // Applications Mica starts inherit this process's environment: a GTK app
    // (a browser, a media tool) then asks the portal for a file dialog instead
    // of drawing its own light one, and session/mica-portals.conf sends it to
    // Mica's picker (mica-portal).
    qputenv("GTK_USE_PORTAL", "1");

    QGuiApplication app(argc, argv);
    QGuiApplication::setApplicationName(QStringLiteral("mica-shell"));
    QGuiApplication::setOrganizationName(QStringLiteral("Mica"));
    QGuiApplication::setQuitOnLastWindowClosed(false);
    // The right-click menus draw Windows 11's own icons: Microsoft's Segoe
    // Fluent Icons, the same font the Settings app uses for its item glyphs.
    QFontDatabase::addApplicationFont(QStringLiteral(":/mica/settings/assets/fonts/SegoeFluentIcons.ttf"));
    // Before anything else: the C++ models are born already translated too.
    QQmlApplicationEngine* qmlEngine = nullptr;
    AppModel* appModel = nullptr;
    DesktopModel* desktopModel = nullptr;
    mica::language::install(QStringLiteral("mica-shell"), [&qmlEngine, &appModel, &desktopModel] {
        if (appModel) {
            appModel->reload(); // app names in the new language (Name[en], Name[de], Name[fr], …)
        }
        if (desktopModel) {
            desktopModel->refresh(); // the Recycle Bin
        }
        if (qmlEngine) {
            qmlEngine->retranslate();
        }
    });

    // "mica-shell --toggle-start": handy for shortcuts and scripts.
    const QStringList args = QGuiApplication::arguments();
    if (args.contains(QStringLiteral("--toggle-start"))) {
        return ShellController::sendToRunningInstance("toggle-start") ? 0 : 1;
    }
    if (ShellController::sendToRunningInstance("ping")) {
        qWarning("mica-shell: already running in this session");
        return 0;
    }

    if (!QGuiApplication::platformName().startsWith(QLatin1String("wayland"))) {
        qWarning("mica-shell: needs a Wayland session (current platform: %s)",
            qPrintable(QGuiApplication::platformName()));
        return 1;
    }

    QIcon::setFallbackThemeName(QStringLiteral("hicolor"));

    Config config;

    AppModel apps;
    appModel = &apps;
    apps.reload();

    ShellController shell;
    shell.setPreferredPrimaryOutput(config.primaryOutput());
    QObject::connect(&config, &Config::primaryOutputChanged, &shell,
        [&shell, &config] { shell.setPreferredPrimaryOutput(config.primaryOutput()); });
    Workspaces workspaces;
    QObject::connect(&shell, &ShellController::workspacesReceived, &workspaces, &Workspaces::update);
    workspaces.query();
    Accessibility accessibility;
    QObject::connect(&shell, &ShellController::accessibilityReceived, &accessibility, &Accessibility::update);
    accessibility.query();
    Network network;
    shell.listen();
    shell.watchSleep();

    ForeignToplevelManager windows;
    TaskbarModel tasks(&apps, &windows);
    WindowCapture capture;
    NotificationServer notifications;
    notifications.registerService();
    TransferMonitor transfers;
    // File operations never use a notification: what is happening, and what
    // went wrong, is in the window of its own (FileOperations.qml). This is
    // the one thing the window has no job for: a transfer that never started.
    QObject::connect(&shell, &ShellController::fileOperationFailed,
        &transfers, &TransferMonitor::report);
    notifications.setDoNotDisturb(config.doNotDisturb());
    QObject::connect(&config, &Config::doNotDisturbChanged, &notifications, &NotificationServer::setDoNotDisturb);
    TrayModel tray;
    tray.start();
    SystemActions system;
    system.setAppModel(&apps);
    // Use the QML caller's output; keyboard focus can change when a menu closes.
    QObject::connect(&system, &SystemActions::chooseAppRequested, &shell, &ShellController::openWithRequested);
    QObject::connect(&system, &SystemActions::chooseAppOnScreenRequested, &shell, &ShellController::openWithOnScreenRequested);
    QObject::connect(&shell, &ShellController::settingsRequested, &system, [&system] { system.trigger(QStringLiteral("settings")); });
    QObject::connect(&shell, &ShellController::filesRequested, &system, [&system] { system.trigger(QStringLiteral("files")); });
    JumpLists jumps(&apps);
    DesktopModel desktop(&apps);
    QObject::connect(&shell, &ShellController::desktopTransferUndoReceived,
        &desktop, &DesktopModel::recordExternalTransfer);
    QObject::connect(&shell, &ShellController::desktopTransferReadyReceived,
        &desktop, &DesktopModel::acknowledgeTransferStart);
    QObject::connect(&desktop, &DesktopModel::chooseAppRequested, &shell, &ShellController::openWithRequested);
    QObject::connect(&desktop, &DesktopModel::chooseAppOnScreenRequested, &shell, &ShellController::openWithOnScreenRequested);
    desktopModel = &desktop;
    ServiceMenus serviceMenus;
    FileProperties properties;
    FileActions fileActions;
    Clipboard clipboard;
    QObject::connect(&shell, &ShellController::clipboardClearRequested, &clipboard, &Clipboard::clear);
    // History turned on or off from Settings (mica-shell.conf).
    QObject::connect(&config, &Config::clipboardChanged, &clipboard,
        [&config, &clipboard] { clipboard.setEnabled(config.clipboardHistory()); });
    // Bluetooth (docs/bluetooth.md §9.2, §9.3): the shell is Mica's UI, and
    // draws the questions Settings doesn't.
    mica::bluetooth::Bluetooth bluetooth(true);
    // Settings says itself that the PC is still visible, while it is open.
    BluetoothPrompts bluetoothPrompts(&bluetooth, &notifications, [&windows] {
        for (const ForeignToplevel* window : windows.windows()) {
            if (window->appId == QLatin1String("mica-settings")
                || window->appId == QLatin1String("mica-settings-gpui")) {
                return true;
            }
        }
        return false;
    });
    QObject::connect(&windows, &ForeignToplevelManager::windowsChanged,
        &bluetoothPrompts, &BluetoothPrompts::settingsWindowsChanged);
    SystemStatus status(&bluetooth);
    Brightness brightness; // every output's, the compositor's (docs/brightness.md §9)
    // The sound (docs/audio.md): apps named after their .desktop file.
    mica::audio::Audio audio;
    audio.setAppResolver(audioAppResolver(apps));
    audio.setBluetooth(&bluetooth); // headsets' batteries
    // The mix follows what plays, unless someone chose otherwise (§8.1).
    audio.applyDefaultSampleRate();
    SoundKeys sound(&audio);
    QObject::connect(&shell, &ShellController::volumeKeyPressed, &sound, &SoundKeys::press);
    MediaKeys media;
    QObject::connect(&shell, &ShellController::mediaKeyPressed, &media, &MediaKeys::press);

    QQmlApplicationEngine engine;
    qmlEngine = &engine;
    // Theme, Style (the shell's mode, accent, icons) and Effects (the blur):
    // Mica.Controls, like the apps.
    Appearance* style = mica::controls::install(engine, Appearance::Mode::Shell);
    style->watch();
    // The look the compositor draws with, computed here (docs/visual-coherence.md
    // §6.6): both modes and the accent (acrylic tint, title bars, the snap
    // preview), and the title bars' Mica colors in the apps' mode, with the
    // formula Mica's apps use for their content (mica.h).
    QColor tint = shell.wallpaperTint(config.wallpaper());
    auto sendLook = [&config, style, &tint] {
        ShellController::sendToCompositor("theme " + config.shellTheme().toLatin1() + ' '
            + config.appTheme().toLatin1() + ' ' + style->accent().name().toLatin1());
        const bool appsLight = config.appTheme() == QLatin1String("light");
        ShellController::sendToCompositor("mica " + micaFromTint(tint, true, appsLight).name().toLatin1() + ' '
            + micaFromTint(tint, false, appsLight).name().toLatin1());
    };
    sendLook();
    QObject::connect(&config, &Config::wallpaperChanged, &shell, [&] {
        tint = shell.wallpaperTint(config.wallpaper());
        sendLook();
    });
    QObject::connect(&config, &Config::themeChanged, &shell, sendLook);
    QObject::connect(style, &Appearance::changed, &shell, sendLook);
    engine.addImageProvider(QStringLiteral("fileicon"), new IconProvider(32));
    engine.addImageProvider(QStringLiteral("wallpaper"), new WallpaperProvider);
    engine.addImageProvider(QStringLiteral("thumbnail"), new ThumbnailProvider(&capture));
    engine.addImageProvider(QStringLiteral("filethumb"), new FileThumbnailProvider);
    engine.addImageProvider(QStringLiteral("notification"), new NotificationImageProvider(&notifications));
    engine.addImageProvider(QStringLiteral("tray"), new TrayImageProvider(&tray));
    engine.addImageProvider(QStringLiteral("clipboard"), new ClipboardImageProvider(&clipboard));
    Snip snip(&engine, &capture, &clipboard, &notifications);
    engine.addImageProvider(QStringLiteral("snip"), new SnipImageProvider(&snip));
    QObject::connect(&shell, &ShellController::snipRequested, &snip, &Snip::start);
    engine.rootContext()->setContextProperty(QStringLiteral("Apps"), &apps);
    engine.rootContext()->setContextProperty(QStringLiteral("Shell"), &shell);
    engine.rootContext()->setContextProperty(QStringLiteral("Config"), &config);
    engine.rootContext()->setContextProperty(QStringLiteral("Desktops"), &workspaces);
    engine.rootContext()->setContextProperty(QStringLiteral("Tasks"), &tasks);
    engine.rootContext()->setContextProperty(QStringLiteral("Transfers"), &transfers);
    engine.rootContext()->setContextProperty(QStringLiteral("Capture"), &capture);
    engine.rootContext()->setContextProperty(QStringLiteral("Notifications"), &notifications);
    engine.rootContext()->setContextProperty(QStringLiteral("Tray"), &tray);
    engine.rootContext()->setContextProperty(QStringLiteral("System"), &system);
    engine.rootContext()->setContextProperty(QStringLiteral("Jumps"), &jumps);
    engine.rootContext()->setContextProperty(QStringLiteral("Desktop"), &desktop);
    engine.rootContext()->setContextProperty(QStringLiteral("ServiceMenus"), &serviceMenus);
    engine.rootContext()->setContextProperty(QStringLiteral("Properties"), &properties);
    engine.rootContext()->setContextProperty(QStringLiteral("FileActions"), &fileActions);
    engine.rootContext()->setContextProperty(QStringLiteral("Clip"), &clipboard);
    engine.rootContext()->setContextProperty(QStringLiteral("Snip"), &snip);
    engine.rootContext()->setContextProperty(QStringLiteral("Status"), &status);
    qmlRegisterSingletonInstance("Mica.Bluetooth", 1, 0, "Bluetooth", &bluetooth);
    engine.rootContext()->setContextProperty(QStringLiteral("BluetoothPrompts"), &bluetoothPrompts);
    engine.rootContext()->setContextProperty(QStringLiteral("Brightness"), &brightness);
    engine.rootContext()->setContextProperty(QStringLiteral("Audio"), &audio);
    engine.rootContext()->setContextProperty(QStringLiteral("Sound"), &sound);
    // The apps' level bars in the quick settings mixer (docs/audio.md §7.1).
    qmlRegisterType<mica::audio::LevelMeter>("Mica.Audio", 1, 0, "LevelMeter");
    engine.rootContext()->setContextProperty(QStringLiteral("Access"), &accessibility);
    engine.rootContext()->setContextProperty(QStringLiteral("Network"), &network);

    QQuickWindow* startMenu = nullptr;
    QQuickWindow* notificationPopups = nullptr;
    for (const Panel& panel : panels) {
        QQuickWindow* window = loadPanel(engine, panel);
        if (!window) {
            qCritical("mica-shell: can't load the QML interface (%s)", panel.qml);
            return 1;
        }
        if (qstrcmp(panel.qml, "StartMenu") == 0) {
            startMenu = window;
        } else if (qstrcmp(panel.qml, "NotificationPopups") == 0) {
            notificationPopups = window;
        }
    }
    placeStartMenu(startMenu, config.taskbarAlignment());
    QObject::connect(&config, &Config::taskbarChanged, startMenu, [&config, startMenu] {
        placeStartMenu(startMenu, config.taskbarAlignment());
    });
    // Wallpapers on every output; the taskbar too, like in Windows (or only on
    // the main one, if the user wants that).
    ScreenWindows wallpapers(&engine, "Wallpaper", setupWallpaper);
    ScreenWindows taskbars(&engine, "Taskbar", setupTaskbar);
    wallpapers.setPreferredPrimary(config.primaryOutput());
    taskbars.setPreferredPrimary(config.primaryOutput());
    QObject::connect(&config, &Config::primaryOutputChanged, &wallpapers,
        [&] { wallpapers.setPreferredPrimary(config.primaryOutput()); });
    QObject::connect(&config, &Config::primaryOutputChanged, &taskbars,
        [&] { taskbars.setPreferredPrimary(config.primaryOutput()); });
    taskbars.setPrimaryOnly(!config.taskbarAllScreens());
    QObject::connect(&config, &Config::taskbarChanged, &taskbars,
        [&config, &taskbars] { taskbars.setPrimaryOnly(!config.taskbarAllScreens()); });
    if (!wallpapers.start() || !taskbars.start()) {
        return 1;
    }

    // An existing layer-shell surface cannot change wl_output while mapped.
    // Recreate only the surface; keep notification models and timers intact.
    QPointer<QScreen> notificationScreen;
    const auto refreshNotifications = [&config, &notifications, notificationPopups, &notificationScreen] {
        QScreen* target = mica::primaryOutputScreen(config.primaryOutput());
        if (!target) {
            notificationPopups->hide();
            return;
        }
        if (notificationScreen != target) {
            notificationPopups->hide();
            notificationPopups->destroy();
            notificationPopups->setScreen(target);
            LayerWindow::get(notificationPopups)->setScreen(target);
            notificationScreen = target;
        }
        if (notifications.count() > 0) notificationPopups->show();
        else notificationPopups->hide();
    };
    QObject::connect(&notifications, &NotificationServer::countChanged, notificationPopups, refreshNotifications);
    QObject::connect(&config, &Config::primaryOutputChanged, notificationPopups, refreshNotifications);
    const auto resyncNotifications = [notificationPopups, refreshNotifications] {
        QTimer::singleShot(0, notificationPopups, refreshNotifications);
    };
    QObject::connect(&app, &QGuiApplication::screenAdded, notificationPopups, resyncNotifications);
    QObject::connect(&app, &QGuiApplication::screenRemoved, notificationPopups, resyncNotifications);
    QObject::connect(&app, &QGuiApplication::primaryScreenChanged, notificationPopups, resyncNotifications);
    refreshNotifications();

    return app.exec();
}
