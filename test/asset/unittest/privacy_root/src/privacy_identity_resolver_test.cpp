/*
 * Copyright (c) 2026 Huawei Device Co., Ltd.
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */

#include "privacy_identity_resolver.h"
#include "he_key_deriver.h"
#include "privacy_protocol.h"
#include "provider_registry.h"
#include <array>
#include <memory>
#include <new>
#include <utility>
#include "privacy_error_code.h"
#include <gtest/gtest.h>
#include <limits>

namespace {
using namespace testing::ext;
using namespace OHOS::Security::PrivacyComputation;

HWTEST(PrivacyIdentityTest, IdentifierTakesPriorityAndIgnoresChangedAppId, TestSize.Level1)
{
    Bytes first;
    Bytes repeated;
    ASSERT_EQ(BuildIdentityMaterial({"stable", "old", 0}, 100, first), PRIVACY_PROTOCOL_SUCCESS);
    ASSERT_EQ(BuildIdentityMaterial({"stable", "new", 0}, 100, repeated), PRIVACY_PROTOCOL_SUCCESS);
    EXPECT_EQ(first, repeated);
    Bytes expected{'s', 't', 'a', 'b', 'l', 'e', '_', '0', 0, 0, 0, 100};
    constexpr uint8_t FIXED_SALT_BYTES = 32;
    for (uint8_t byte = 0; byte < FIXED_SALT_BYTES; ++byte) {
        expected.push_back(byte);
    }
    EXPECT_EQ(first, expected);
}

HWTEST(PrivacyIdentityTest, EmptyIdentifierUsesAppIdWithSameEncoding, TestSize.Level1)
{
    Bytes identifier;
    Bytes fallback;
    ASSERT_EQ(BuildIdentityMaterial({"application", "ignored", 0}, 100, identifier), PRIVACY_PROTOCOL_SUCCESS);
    ASSERT_EQ(BuildIdentityMaterial({"", "application", 0}, 100, fallback), PRIVACY_PROTOCOL_SUCCESS);
    EXPECT_EQ(identifier, fallback);
}

HWTEST(PrivacyIdentityTest, ApplicationCloneAndUserRemainIsolated, TestSize.Level1)
{
    for (const auto &application : {ApplicationIdentity{"stable", "legacy", 0},
                                   ApplicationIdentity{"", "legacy", 0}}) {
        Bytes first;
        Bytes other;
        ASSERT_EQ(BuildIdentityMaterial(application, 100, first), PRIVACY_PROTOCOL_SUCCESS);
        auto clone = application;
        clone.appIndex = 1;
        ASSERT_EQ(BuildIdentityMaterial(clone, 100, other), PRIVACY_PROTOCOL_SUCCESS);
        EXPECT_NE(first, other);
        ASSERT_EQ(BuildIdentityMaterial(application, 101, other), PRIVACY_PROTOCOL_SUCCESS);
        EXPECT_NE(first, other);
        auto different = application;
        different.appIdentifier = "different";
        ASSERT_EQ(BuildIdentityMaterial(different, 100, other), PRIVACY_PROTOCOL_SUCCESS);
        EXPECT_NE(first, other);
    }
}

HWTEST(PrivacyIdentityTest, InvalidIdentityPreservesOutput, TestSize.Level2)
{
    const Bytes sentinel{1, 2, 3};
    Bytes output = sentinel;
    EXPECT_EQ(BuildIdentityMaterial({"", "", 0}, 100, output), PRIVACY_PROTOCOL_INVALID_ARGUMENT);
    EXPECT_EQ(output, sentinel);
    EXPECT_EQ(BuildIdentityMaterial({"stable", "legacy", -1}, 100, output), PRIVACY_PROTOCOL_INVALID_ARGUMENT);
    EXPECT_EQ(output, sentinel);
    CallerIdentity identity{100, sentinel};
    EXPECT_EQ(PrepareIdentity(std::numeric_limits<uint32_t>::max(), identity), PRIVACY_PROTOCOL_INVALID_ARGUMENT);
    EXPECT_EQ(identity.keyMaterial, sentinel);
}

HWTEST(PrivacyIdentityTest, IdentifierAppearingChangesMaterialWithoutRecovery, TestSize.Level2)
{
    Bytes previous;
    Bytes current;
    ASSERT_EQ(BuildIdentityMaterial({"", "legacy", 0}, 100, previous), PRIVACY_PROTOCOL_SUCCESS);
    ASSERT_EQ(BuildIdentityMaterial({"stable", "legacy", 0}, 100, current), PRIVACY_PROTOCOL_SUCCESS);
    EXPECT_NE(previous, current);
}
class IdentitySeedDeriver final : public internal::IHeSeedDeriver {
public:
    int32_t Derive(const CallerIdentity &, const std::array<uint8_t, internal::kIdentityHashSize> &hash,
        internal::HeSeed &seed) const noexcept override
    {
        seed.bytes = hash;
        return PRIVACY_PROTOCOL_SUCCESS;
    }
};

class PrivacyIdentityWorkflowTest : public testing::Test {
public:
    void TearDown() override
    {
        internal::SetHeSeedDeriver(nullptr);
        internal::SetHEEngine(nullptr);
    }
};

HWTEST_F(PrivacyIdentityWorkflowTest, BothIdentitySourcesCompletePsiAndPir, TestSize.Level1)
{
    auto deriver = std::shared_ptr<IdentitySeedDeriver>(new (std::nothrow) IdentitySeedDeriver());
    ASSERT_NE(deriver, nullptr);
    internal::SetHeSeedDeriver(deriver);
    for (const auto &application : {ApplicationIdentity{"stable", "legacy", 0},
                                   ApplicationIdentity{"", "legacy", 0}}) {
        CallerIdentity identity{100};
        ASSERT_EQ(BuildIdentityMaterial(application, identity.userId, identity.keyMaterial), PRIVACY_PROTOCOL_SUCCESS);
        for (const auto &protocol : {PrivacyProtocol{DataSetSize::SIZE_512, ProtocolType::PSI_PROTOCOL},
                                    PrivacyProtocol{DataSetSize::SIZE_256, ProtocolType::PIR_PROTOCOL}}) {
            Bytes target;
            ASSERT_EQ(GenPrivacyTarget({Bytes{'q'}, HashAlg::SHA256}, protocol, identity, target),
                PRIVACY_PROTOCOL_SUCCESS);
            PrivacySearchResult encrypted;
            ASSERT_EQ(PrivacySearch(target, {{Bytes{'q'}, HashAlg::SHA256, Bytes{1, 2}}}, protocol, encrypted),
                PRIVACY_PROTOCOL_SUCCESS);
            std::vector<Bytes> plaintexts;
            for (const auto &ciphertext : encrypted.resultCipherText) {
                Bytes plaintext;
                ASSERT_EQ(DecryptCiphertext(ciphertext, protocol, identity, plaintext), PRIVACY_PROTOCOL_SUCCESS);
                plaintexts.push_back(std::move(plaintext));
            }
            SearchResult result;
            ASSERT_EQ(PostProcessSearchResult(plaintexts, encrypted.valueCipherText, protocol, result),
                PRIVACY_PROTOCOL_SUCCESS);
            EXPECT_TRUE(result.matchedResult);
            if (protocol.protocolType == ProtocolType::PIR_PROTOCOL) {
                ASSERT_TRUE(result.attachedValues.has_value());
                EXPECT_EQ(*result.attachedValues, std::vector<Bytes>({{1, 2}}));
            }
        }
    }
}
} // namespace
