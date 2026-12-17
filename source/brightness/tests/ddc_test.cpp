// SPDX-FileCopyrightText: 2026 Brando Giuffrida
// SPDX-License-Identifier: GPL-3.0-or-later

// The DDC/CI messages (ddc.h), against the bytes captured on the monitors of
// docs/brightness.md §3.

extern "C" {
#include "ddc.h"
#include "fake.h"
}

#include <gtest/gtest.h>

#include <vector>

namespace {

// The Mi's real reply at 100/100 (§3).
const std::vector<uint8_t> captured = { 0x6e, 0x88, 0x02, 0x00, 0x10, 0x00, 0x00, 0x64, 0x00, 0x64, 0xa4 };

enum mica_ddc_reply parse(const std::vector<uint8_t>& bytes, uint16_t* value = nullptr, uint16_t* max = nullptr)
{
    uint16_t v = 0, m = 0;
    enum mica_ddc_reply reply = mica_ddc_parse_reply(bytes.data(), bytes.size(), MICA_DDC_BRIGHTNESS, &v, &m);
    if (value) {
        *value = v;
    }
    if (max) {
        *max = m;
    }
    return reply;
}

} // namespace

TEST(Ddc, GetRequestIsTheStandardOne)
{
    uint8_t bytes[MICA_DDC_GET_LENGTH];
    ASSERT_EQ(mica_ddc_encode_get(bytes, MICA_DDC_BRIGHTNESS), 5u);
    EXPECT_EQ(std::vector<uint8_t>(bytes, bytes + 5), (std::vector<uint8_t> { 0x51, 0x82, 0x01, 0x10, 0xac }));
}

TEST(Ddc, SetRequestCarriesTheValueBigEndian)
{
    uint8_t bytes[MICA_DDC_SET_LENGTH];
    ASSERT_EQ(mica_ddc_encode_set(bytes, MICA_DDC_BRIGHTNESS, 100), 7u);
    EXPECT_EQ(std::vector<uint8_t>(bytes, bytes + 7),
        (std::vector<uint8_t> { 0x51, 0x84, 0x03, 0x10, 0x00, 0x64, 0xcc }));
    mica_ddc_encode_set(bytes, MICA_DDC_BRIGHTNESS, 0x1234);
    EXPECT_EQ(bytes[4], 0x12);
    EXPECT_EQ(bytes[5], 0x34);
}

TEST(Ddc, ParsesTheCapturedReply)
{
    uint16_t value = 0, max = 0;
    ASSERT_EQ(parse(captured, &value, &max), MICA_DDC_REPLY_OK);
    EXPECT_EQ(value, 100);
    EXPECT_EQ(max, 100);
}

TEST(Ddc, RejectsTheMiFixedBlock)
{
    std::vector<uint8_t> block(mica_fake_mi_block, mica_fake_mi_block + MICA_DDC_REPLY_LENGTH);
    EXPECT_EQ(parse(block), MICA_DDC_REPLY_BAD);
}

TEST(Ddc, RecognizesANullMessage)
{
    std::vector<uint8_t> null = { 0x6e, 0x80, 0xbe, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff };
    EXPECT_EQ(parse(null), MICA_DDC_REPLY_NULL);
    null[2] = 0xbf;
    EXPECT_EQ(parse(null), MICA_DDC_REPLY_BAD);
}

TEST(Ddc, RejectsShortReads)
{
    for (size_t length = 0; length < captured.size(); ++length) {
        EXPECT_NE(parse(std::vector<uint8_t>(captured.begin(), captured.begin() + length)), MICA_DDC_REPLY_OK)
            << length;
    }
}

// Every single bit flipped anywhere in the reply is caught.
TEST(Ddc, NoCorruptedReplyIsAccepted)
{
    for (size_t byte = 0; byte < captured.size(); ++byte) {
        for (int bit = 0; bit < 8; ++bit) {
            std::vector<uint8_t> bytes = captured;
            bytes[byte] ^= 1 << bit;
            EXPECT_EQ(parse(bytes), MICA_DDC_REPLY_BAD) << "byte " << byte << " bit " << bit;
        }
    }
}

TEST(Ddc, ReplyForAnotherFeatureIsBad)
{
    uint8_t bytes[MICA_DDC_REPLY_LENGTH];
    mica_ddc_encode_reply(bytes, 0x12, true, 50, 100);
    EXPECT_EQ(parse(std::vector<uint8_t>(bytes, bytes + sizeof(bytes))), MICA_DDC_REPLY_BAD);
}

TEST(Ddc, UnsupportedFeature)
{
    uint8_t bytes[MICA_DDC_REPLY_LENGTH];
    mica_ddc_encode_reply(bytes, MICA_DDC_BRIGHTNESS, false, 0, 0);
    EXPECT_EQ(parse(std::vector<uint8_t>(bytes, bytes + sizeof(bytes))), MICA_DDC_REPLY_UNSUPPORTED);
}

TEST(Ddc, EncodedReplyIsTheCapturedOne)
{
    uint8_t bytes[MICA_DDC_REPLY_LENGTH];
    mica_ddc_encode_reply(bytes, MICA_DDC_BRIGHTNESS, true, 100, 100);
    EXPECT_EQ(std::vector<uint8_t>(bytes, bytes + sizeof(bytes)), captured);
}

TEST(Ddc, MonitorSideDecodesRequests)
{
    uint8_t bytes[MICA_DDC_SET_LENGTH];
    mica_ddc_encode_get(bytes, MICA_DDC_BRIGHTNESS);
    mica_ddc_request request = mica_ddc_parse_request(bytes, MICA_DDC_GET_LENGTH);
    EXPECT_EQ(request.kind, MICA_DDC_REQUEST_GET);
    EXPECT_EQ(request.feature, MICA_DDC_BRIGHTNESS);

    mica_ddc_encode_set(bytes, MICA_DDC_BRIGHTNESS, 321);
    request = mica_ddc_parse_request(bytes, MICA_DDC_SET_LENGTH);
    EXPECT_EQ(request.kind, MICA_DDC_REQUEST_SET);
    EXPECT_EQ(request.value, 321);

    bytes[6] ^= 1;
    EXPECT_EQ(mica_ddc_parse_request(bytes, MICA_DDC_SET_LENGTH).kind, MICA_DDC_REQUEST_INVALID);
    EXPECT_EQ(mica_ddc_parse_request(bytes, 3).kind, MICA_DDC_REQUEST_INVALID);
}
