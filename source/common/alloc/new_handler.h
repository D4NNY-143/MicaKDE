// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_NEW_HANDLER_H
#define MICA_NEW_HANDLER_H

// The C++ processes' answer to a failed operator new
// (docs/memory-allocation-policy.md, "Scope"): the same one-line report as
// the C helpers, then abort(), and the supervisor restarts what it watches.
// Installed first thing in main:
//   mica::install_new_handler("mica-shell");

#include "alloc/alloc.h"

#include <new>

namespace mica {

inline const char *new_handler_process = "?";

[[noreturn]] inline void report_failed_new()
{
    mica_new_failed(new_handler_process);
}

inline void install_new_handler(const char *process)
{
    new_handler_process = process;
    std::set_new_handler(report_failed_new);
}

} // namespace mica

#endif
