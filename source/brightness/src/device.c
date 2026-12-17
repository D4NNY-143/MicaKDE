// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#include "device.h"

#include <errno.h>
#include <string.h>

int mica_device_open(struct mica_device *device, const char *connector, const char *sysfs,
    const char *fake_path, struct mica_clock *clock, char *error, size_t size)
{
    memset(device, 0, sizeof(*device));
    if (fake_path && *fake_path) {
        device->is_fake = true;
        int found = mica_fake_load(&device->fake, fake_path, connector, error, size);
        if (found == -ENOENT) {
            device->fake.no_bus = true; // no section: as if the connector had no bus
        } else if (found < 0) {
            return found;
        }
        device->has_bus = !device->fake.no_bus;
        mica_fake_start(&device->fake, clock);
        device->transport = mica_fake_transport(&device->fake);
        return 0;
    }
    if (mica_i2c_find_bus(sysfs, connector, device->bus, sizeof(device->bus), &device->how) == 0) {
        device->has_bus = true;
        mica_i2c_init(&device->i2c, device->bus);
        device->transport = mica_i2c_transport(&device->i2c);
        return 0;
    }
    mica_fake_defaults(&device->fake);
    device->fake.no_bus = true;
    mica_fake_start(&device->fake, clock);
    device->transport = mica_fake_transport(&device->fake);
    return 0;
}
