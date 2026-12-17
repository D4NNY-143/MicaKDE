// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

#ifndef MICA_BT_QUESTION_H
#define MICA_BT_QUESTION_H

// The agent's questions (docs/bluetooth.md §6.4, §7.2): their kinds, the
// answers each kind accepts, the legacy PIN rule and the names of
// services. No D-Bus here: plain C, unit-tested.

#include <stdbool.h>
#include <stdint.h>

enum mica_bt_question_kind {
    MICA_BT_CONFIRM_PASSKEY,
    MICA_BT_AUTHORIZE_PAIRING,
    MICA_BT_AUTHORIZE_SERVICE,
    MICA_BT_ENTER_PASSKEY,
    MICA_BT_ENTER_PIN,
    MICA_BT_SHOW_PASSKEY,
    MICA_BT_SHOW_PIN,
};

// "confirm-passkey", "authorize-pairing"...
const char *mica_bt_question_kind_name(enum mica_bt_question_kind kind);

enum mica_bt_response {
    MICA_BT_ACCEPT,
    MICA_BT_REJECT,
    MICA_BT_CANCEL,
};

enum mica_bt_answer_check {
    MICA_BT_ANSWER_OK,
    MICA_BT_WRONG_RESPONSE, // not a response this kind accepts
    MICA_BT_INVALID_VALUE,
};

// Checks an Answer to a question of `kind` (§7.2). On MICA_BT_ANSWER_OK,
// `response` is set, and `passkey` for an accepted enter-passkey.
// accept, reject: confirm-passkey, authorize-pairing, authorize-service,
//   with an empty value;
// accept: enter-passkey with a decimal 0-999999, enter-pin with 1-16 bytes
//   of UTF-8 and no control characters;
// cancel: enter-passkey, enter-pin, show-passkey, show-pin, with an empty
//   value.
enum mica_bt_answer_check mica_bt_check_answer(enum mica_bt_question_kind kind, const char *response,
    const char *value, enum mica_bt_response *out, uint32_t *passkey);

// How a legacy PIN request (RequestPinCode) is answered (§6.4).
enum mica_bt_legacy {
    MICA_BT_LEGACY_ASK, // the user types the PIN
    MICA_BT_LEGACY_0000,
    MICA_BT_LEGACY_SHOW_RANDOM, // a random 6-digit PIN, shown for typing on the device
};

// For a device of `type` (mica_bt_device_type), and whether an Add of
// the user's is behind the request: a keyboard gets a random PIN; mice,
// gamepads and audio devices get 0000; any other device, and any request
// the user did not start, asks the user.
enum mica_bt_legacy mica_bt_legacy_pin(const char *type, bool solicited);

// A service's name in plain words, from its UUID ("audio streaming" for
// A2DP); the UUID itself when it isn't known.
const char *mica_bt_service_name(const char *uuid);

#endif
