// SPDX-FileCopyrightText: 2026 Mica contributors
// SPDX-License-Identifier: GPL-3.0-or-later

#pragma once

#include <QStringList>

namespace mica {

// One literal POSIX shell word. Close the quotes around each escaped apostrophe.
inline QString shellQuote(QString text)
{
    text.replace(u'\'', QStringLiteral("'\\''"));
    return u'\'' + text + u'\'';
}

inline QString shellArguments(QStringList paths)
{
    for (QString& path : paths) {
        path = shellQuote(path);
    }
    return paths.join(u' ');
}

} // namespace mica
