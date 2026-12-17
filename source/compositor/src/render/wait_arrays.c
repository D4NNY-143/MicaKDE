// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#include "render/wait_arrays.h"
#include "alloc/alloc.h"
#include "util.h"

void mica_wait_arrays_reserve(VkSemaphoreSubmitInfo **infos, int *infos_capacity,
    VkSemaphore **semaphores, int *semaphores_capacity, int count)
{
    *infos = mica_grow(*infos, infos_capacity, count, sizeof(**infos));
    *semaphores = mica_grow(*semaphores, semaphores_capacity, count, sizeof(**semaphores));
}
