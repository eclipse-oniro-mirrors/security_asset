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

#include "privacy_protocol.h"
#include "he_key_deriver.h"
#include "soft_he_engine.h"
#include "protocol_mapper.h"
#include <gtest/gtest.h>
#include <new>

namespace {
using namespace OHOS::Security::PrivacyComputation;
namespace Internal = OHOS::Security::PrivacyComputation::internal;

class TestSeedDeriver final : public Internal::IHeSeedDeriver {
public:
    int32_t Derive(const CallerIdentity &, const std::array<uint8_t, Internal::kIdentityHashSize> &,
        Internal::HeSeed &seed) const noexcept override
    {
        ++calls;
        seed.bytes.fill(1);
        return PRIVACY_PROTOCOL_SUCCESS;
    }

    mutable uint32_t calls = 0;
};

TEST(PrivacyHeUnavailableTest, PublicOperationsReachEncryptionAndDecryption)
{
    auto deriver = std::shared_ptr<TestSeedDeriver>(new (std::nothrow) TestSeedDeriver());
    ASSERT_NE(deriver, nullptr);
    Internal::SetHeSeedDeriver(deriver);
    constexpr size_t keyBytes = 32;
    const TargetInput target{Bytes(keyBytes, 1), HashAlg::NONE};
    Bytes output{1, 2, 3};
    const Bytes expected = output;
    EXPECT_EQ(GenPrivacyTarget(target, {}, {}, output), PRIVACY_PROTOCOL_BACKEND_UNAVAILABLE);
    EXPECT_EQ(output, expected);
    EXPECT_EQ(DecryptCiphertext({1}, {}, {}, output), PRIVACY_PROTOCOL_BACKEND_UNAVAILABLE);
    EXPECT_EQ(output, expected);
    EXPECT_EQ(deriver->calls, 2U);
    Internal::SetHeSeedDeriver(nullptr);
}

TEST(PrivacyHeUnavailableTest, FactoryRegistersCompatibleEngineWithUnavailableOperations)
{
    EXPECT_EQ(Internal::EnsureDefaultHeEngineInstalled(), PRIVACY_PROTOCOL_SUCCESS);
    const auto engine = Internal::GetSoftHeEngine();
    ASSERT_NE(engine, nullptr);
    Internal::ProtocolParams params;
    ASSERT_EQ(Internal::MapPrivacyProtocol({}, params), PRIVACY_PROTOCOL_SUCCESS);
    EXPECT_TRUE(engine->IsCompatible(params));
    std::unique_ptr<Internal::HeEvaluation> evaluation;
    EXPECT_EQ(engine->CreateEvaluation({1}, evaluation), PRIVACY_PROTOCOL_BACKEND_UNAVAILABLE);
    EXPECT_EQ(evaluation, nullptr);
}

TEST(PrivacyHeUnavailableTest, SearchPropagatesUnavailableWithoutChangingOutput)
{
    constexpr size_t keyBytes = 32;
    const Element element{Bytes(keyBytes, 1), HashAlg::NONE, std::nullopt};
    PrivacySearchResult result;
    result.resultCipherText = {{1, 2, 3}};
    const auto expected = result.resultCipherText;
    EXPECT_EQ(PrivacySearch({1}, {element}, {}, result), PRIVACY_PROTOCOL_BACKEND_UNAVAILABLE);
    EXPECT_EQ(result.resultCipherText, expected);
}
} // namespace
