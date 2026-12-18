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

// White-box branch coverage for services/asset/privacy/src.
//
// privacy_service.cpp, privacy_identity_resolver.cpp and huks_seed_deriver.cpp
// are compiled into this binary. mock/ shadows the samgr, BMS and OS account
// headers and the HUKS key APIs are replaced, so every identity, root-key
// policy and output-contract branch is reachable without a deployed Asset SA,
// BMS or HUKS CE key.

#include "privacy_identity_resolver.h"
#include "privacy_limits.h"
#include "privacy_protocol.h"
#include "privacy_request.h"
#include "privacy_test_state.h"

#include "hks_error_code.h"

#include <gtest/gtest.h>

#include <algorithm>
#include <cstdint>
#include <optional>
#include <vector>

namespace {
using namespace testing::ext;
using namespace OHOS::Security::PrivacyComputation;

constexpr uint32_t CALLER_UID = 20010001;
constexpr uint32_t ELEMENT_BYTES = 64;
constexpr uint8_t ELEMENT_BYTE = 0x45;
constexpr uint8_t SENTINEL = 0x5A;
constexpr uint32_t SHA256_ALG = 1;
constexpr uint32_t SIZE_512_VALUE = 2;
constexpr uint32_t PSI_VALUE = 0;
constexpr int32_t BUNDLE_MANAGER_SA_ID = 401;

Bytes ElementData()
{
    return Bytes(ELEMENT_BYTES, ELEMENT_BYTE);
}

PrivacyTargetRequest TargetRequest(const Bytes &element, uint32_t hashAlg = SHA256_ALG,
                                   uint32_t dataSetSize = SIZE_512_VALUE, uint32_t protocolType = PSI_VALUE)
{
    return PrivacyTargetRequest{{dataSetSize, protocolType}, hashAlg,
                                {element.empty() ? nullptr : element.data(),
                                 static_cast<uint32_t>(element.size())}};
}

PrivacyDecryptRequest DecryptRequest(const Bytes &ciphertext, uint32_t dataSetSize = SIZE_512_VALUE,
                                     uint32_t protocolType = PSI_VALUE)
{
    return PrivacyDecryptRequest{{dataSetSize, protocolType},
                                 {ciphertext.empty() ? nullptr : ciphertext.data(),
                                  static_cast<uint32_t>(ciphertext.size())}};
}

// Caller-owned storage pre-filled with a sentinel so failures can assert that
// the service never commits partial output.
class OutputBuffer final {
public:
    explicit OutputBuffer(uint32_t capacity) : storage_(capacity, SENTINEL), buffer_{storage_.data(), capacity} {}

    Bytes Written() const
    {
        return Bytes(storage_.begin(), storage_.begin() + buffer_.size);
    }

    bool Intact() const
    {
        return std::all_of(storage_.begin(), storage_.end(), [](uint8_t value) { return value == SENTINEL; });
    }

    Bytes storage_;
    PrivacyBuffer buffer_;
};

class PrivacySaTest : public testing::Test {
public:
    void SetUp() override
    {
        PrivacyServiceMock::ResetMocks();
    }
};

/**
 * @tc.name: PrepareIdentityUsesAppIdentifier
 * @tc.desc: Select appIdentifier and encode appIndex, big-endian userId and the fixed salt.
 * @tc.type: FUNC
 */
HWTEST_F(PrivacySaTest, PrepareIdentityUsesAppIdentifier, TestSize.Level1)
{
    Bytes expected;
    ASSERT_EQ(BuildIdentityMaterial({"com.ohos.privacy.test", "com.ohos.privacy.test.appid", 0}, 100, expected),
              PRIVACY_PROTOCOL_SUCCESS);
    CallerIdentity identity{};
    ASSERT_EQ(PrepareIdentity(CALLER_UID, identity), PRIVACY_PROTOCOL_SUCCESS);
    EXPECT_EQ(identity.userId, 100U);
    EXPECT_EQ(identity.keyMaterial, expected);
    EXPECT_EQ(PrivacyServiceMock::Platform().lastAccountUid, static_cast<int32_t>(CALLER_UID));
    EXPECT_EQ(PrivacyServiceMock::Platform().lastAbilityId, BUNDLE_MANAGER_SA_ID);
    EXPECT_EQ(PrivacyServiceMock::Platform().lastUid, static_cast<int32_t>(CALLER_UID));
    EXPECT_EQ(PrivacyServiceMock::Platform().bundleQueries, 1U);
}

/**
 * @tc.name: PrepareIdentityFallsBackToAppId
 * @tc.desc: A successfully queried empty appIdentifier falls back to appId with the same encoding.
 * @tc.type: FUNC
 */
HWTEST_F(PrivacySaTest, PrepareIdentityFallsBackToAppId, TestSize.Level1)
{
    PrivacyServiceMock::Platform().appIdentifier.clear();
    PrivacyServiceMock::Platform().appId = "legacy.appid";
    Bytes expected;
    ASSERT_EQ(BuildIdentityMaterial({"", "legacy.appid", 0}, 100, expected), PRIVACY_PROTOCOL_SUCCESS);
    CallerIdentity identity{};
    ASSERT_EQ(PrepareIdentity(CALLER_UID, identity), PRIVACY_PROTOCOL_SUCCESS);
    EXPECT_EQ(identity.keyMaterial, expected);
}

/**
 * @tc.name: PrepareIdentityRejectsInvalidIdentity
 * @tc.desc: Reject two empty identifiers and a negative appIndex without touching the output.
 * @tc.type: FUNC
 */
HWTEST_F(PrivacySaTest, PrepareIdentityRejectsInvalidIdentity, TestSize.Level2)
{
    const Bytes sentinel{1, 2, 3};
    for (const auto &application : {ApplicationIdentity{"", "", 0}, ApplicationIdentity{"stable", "legacy", -1}}) {
        PrivacyServiceMock::ResetMocks();
        PrivacyServiceMock::Platform().appIdentifier = application.appIdentifier;
        PrivacyServiceMock::Platform().appId = application.appId;
        PrivacyServiceMock::Platform().appIndex = application.appIndex;
        CallerIdentity identity{100, sentinel};
        EXPECT_EQ(PrepareIdentity(CALLER_UID, identity), PRIVACY_PROTOCOL_INVALID_ARGUMENT);
        EXPECT_EQ(identity.userId, 100U);
        EXPECT_EQ(identity.keyMaterial, sentinel);
        EXPECT_EQ(PrivacyServiceMock::Platform().bundleQueries, 1U);
    }
}

/**
 * @tc.name: PrepareIdentityRejectsOutOfRangeUid
 * @tc.desc: Reject a uid wider than the OSAccount integer range before any system query.
 * @tc.type: FUNC
 */
HWTEST_F(PrivacySaTest, PrepareIdentityRejectsOutOfRangeUid, TestSize.Level2)
{
    const Bytes sentinel{1, 2, 3};
    CallerIdentity identity{100, sentinel};
    EXPECT_EQ(PrepareIdentity(UINT32_MAX, identity), PRIVACY_PROTOCOL_INVALID_ARGUMENT);
    EXPECT_EQ(identity.userId, 100U);
    EXPECT_EQ(identity.keyMaterial, sentinel);
    EXPECT_EQ(PrivacyServiceMock::Platform().lastAccountUid, -1);
    EXPECT_EQ(PrivacyServiceMock::Platform().bundleQueries, 0U);
}

/**
 * @tc.name: PrepareIdentityRejectsAccountAndServiceFailures
 * @tc.desc: Map every trust boundary failure to the internal error and stop before the next query.
 * @tc.type: FUNC
 */
HWTEST_F(PrivacySaTest, PrepareIdentityRejectsAccountAndServiceFailures, TestSize.Level2)
{
    CallerIdentity identity{};
    PrivacyServiceMock::Platform().accountStatus = -1;
    EXPECT_EQ(PrepareIdentity(CALLER_UID, identity), PRIVACY_PROTOCOL_INTERNAL_ERROR);

    PrivacyServiceMock::ResetMocks();
    PrivacyServiceMock::Platform().userId = -1;
    EXPECT_EQ(PrepareIdentity(CALLER_UID, identity), PRIVACY_PROTOCOL_INTERNAL_ERROR);

    PrivacyServiceMock::ResetMocks();
    PrivacyServiceMock::Platform().managerUnavailable = true;
    EXPECT_EQ(PrepareIdentity(CALLER_UID, identity), PRIVACY_PROTOCOL_INTERNAL_ERROR);
    EXPECT_EQ(PrivacyServiceMock::Platform().bundleQueries, 0U);

    PrivacyServiceMock::ResetMocks();
    PrivacyServiceMock::Platform().remoteUnavailable = true;
    EXPECT_EQ(PrepareIdentity(CALLER_UID, identity), PRIVACY_PROTOCOL_INTERNAL_ERROR);
    EXPECT_EQ(PrivacyServiceMock::Platform().lastAbilityId, BUNDLE_MANAGER_SA_ID);
    EXPECT_EQ(PrivacyServiceMock::Platform().bundleQueries, 0U);

    PrivacyServiceMock::ResetMocks();
    PrivacyServiceMock::Platform().interfaceUnavailable = true;
    EXPECT_EQ(PrepareIdentity(CALLER_UID, identity), PRIVACY_PROTOCOL_INTERNAL_ERROR);
    EXPECT_EQ(PrivacyServiceMock::Platform().bundleQueries, 0U);

    PrivacyServiceMock::ResetMocks();
    PrivacyServiceMock::Platform().bundleStatus = -1;
    EXPECT_EQ(PrepareIdentity(CALLER_UID, identity), PRIVACY_PROTOCOL_INTERNAL_ERROR);
    EXPECT_EQ(PrivacyServiceMock::Platform().bundleQueries, 1U);
}

/**
 * @tc.name: GenTargetRejectsMissingPointers
 * @tc.desc: Reject a null request, a null reply and a reply without storage.
 * @tc.type: FUNC
 */
HWTEST_F(PrivacySaTest, GenTargetRejectsMissingPointers, TestSize.Level2)
{
    const auto element = ElementData();
    auto request = TargetRequest(element);
    OutputBuffer output(MAX_TARGET_RESULT_BYTES);
    EXPECT_EQ(AssetGenPrivacyTarget(CALLER_UID, nullptr, &output.buffer_), PRIVACY_PROTOCOL_INVALID_ARGUMENT);
    EXPECT_EQ(AssetGenPrivacyTarget(CALLER_UID, &request, nullptr), PRIVACY_PROTOCOL_INVALID_ARGUMENT);
    PrivacyBuffer missing{nullptr, MAX_TARGET_RESULT_BYTES};
    EXPECT_EQ(AssetGenPrivacyTarget(CALLER_UID, &request, &missing), PRIVACY_PROTOCOL_INVALID_ARGUMENT);
    EXPECT_TRUE(output.Intact());
    EXPECT_EQ(PrivacyServiceMock::Platform().bundleQueries, 0U);
}

/**
 * @tc.name: GenTargetRejectsOutOfRangeContract
 * @tc.desc: Reject an out-of-range hash, dataset or protocol enum and an unsupported preset combination.
 * @tc.type: FUNC
 */
HWTEST_F(PrivacySaTest, GenTargetRejectsOutOfRangeContract, TestSize.Level2)
{
    const auto element = ElementData();
    OutputBuffer output(MAX_TARGET_RESULT_BYTES);
    const std::vector<PrivacyTargetRequest> requests{
        TargetRequest(element, 4),
        TargetRequest(element, UINT32_MAX),
        TargetRequest(element, SHA256_ALG, 3),
        TargetRequest(element, SHA256_ALG, SIZE_512_VALUE, 2),
        TargetRequest(element, SHA256_ALG, SIZE_512_VALUE, 1),
        TargetRequest(element, SHA256_ALG, 1, PSI_VALUE),
    };
    for (const auto &request : requests) {
        PrivacyServiceMock::ResetMocks();
        EXPECT_EQ(AssetGenPrivacyTarget(CALLER_UID, &request, &output.buffer_), PRIVACY_PROTOCOL_INVALID_ARGUMENT);
        EXPECT_EQ(PrivacyServiceMock::Platform().bundleQueries, 0U);
    }
    EXPECT_TRUE(output.Intact());
}

/**
 * @tc.name: GenTargetRejectsMalformedElement
 * @tc.desc: Reject a null element view and pass an empty element down to the protocol validator.
 * @tc.type: FUNC
 */
HWTEST_F(PrivacySaTest, GenTargetRejectsMalformedElement, TestSize.Level2)
{
    OutputBuffer output(MAX_TARGET_RESULT_BYTES);
    PrivacyTargetRequest nullElement{{SIZE_512_VALUE, PSI_VALUE}, SHA256_ALG, {nullptr, ELEMENT_BYTES}};
    EXPECT_EQ(AssetGenPrivacyTarget(CALLER_UID, &nullElement, &output.buffer_), PRIVACY_PROTOCOL_INVALID_ARGUMENT);
    EXPECT_EQ(PrivacyServiceMock::Platform().bundleQueries, 0U);

    PrivacyServiceMock::ResetMocks();
    PrivacyTargetRequest emptyElement{{SIZE_512_VALUE, PSI_VALUE}, SHA256_ALG, {nullptr, 0}};
    EXPECT_EQ(AssetGenPrivacyTarget(CALLER_UID, &emptyElement, &output.buffer_), PRIVACY_PROTOCOL_INVALID_ARGUMENT);
    EXPECT_EQ(PrivacyServiceMock::Platform().bundleQueries, 1U);
    EXPECT_EQ(PrivacyServiceMock::Huks().exists, 1U);
    EXPECT_TRUE(output.Intact());
}

/**
 * @tc.name: GenTargetPropagatesIdentityFailures
 * @tc.desc: Propagate trust boundary failures and never reach HUKS when the identity is rejected.
 * @tc.type: FUNC
 */
HWTEST_F(PrivacySaTest, GenTargetPropagatesIdentityFailures, TestSize.Level2)
{
    const auto element = ElementData();
    auto request = TargetRequest(element);
    OutputBuffer output(MAX_TARGET_RESULT_BYTES);
    PrivacyServiceMock::Platform().managerUnavailable = true;
    EXPECT_EQ(AssetGenPrivacyTarget(CALLER_UID, &request, &output.buffer_), PRIVACY_PROTOCOL_INTERNAL_ERROR);
    EXPECT_EQ(PrivacyServiceMock::Huks().exists, 0U);

    PrivacyServiceMock::ResetMocks();
    PrivacyServiceMock::Platform().appIdentifier.clear();
    PrivacyServiceMock::Platform().appId.clear();
    EXPECT_EQ(AssetGenPrivacyTarget(CALLER_UID, &request, &output.buffer_), PRIVACY_PROTOCOL_INVALID_ARGUMENT);
    EXPECT_EQ(PrivacyServiceMock::Huks().exists, 0U);
    EXPECT_TRUE(output.Intact());
}

/**
 * @tc.name: GenTargetAppliesCreateIfMissingRootPolicy
 * @tc.desc: Reject a failing root query and create the root only for target generation.
 * @tc.type: FUNC
 */
HWTEST_F(PrivacySaTest, GenTargetAppliesCreateIfMissingRootPolicy, TestSize.Level2)
{
    const auto element = ElementData();
    auto request = TargetRequest(element);
    OutputBuffer output(MAX_TARGET_RESULT_BYTES);
    PrivacyServiceMock::Huks().existResult = HKS_ERROR_NO_PERMISSION;
    EXPECT_EQ(AssetGenPrivacyTarget(CALLER_UID, &request, &output.buffer_), PRIVACY_PROTOCOL_CRYPTO_ERROR);
    EXPECT_EQ(PrivacyServiceMock::Huks().exists, 1U);
    EXPECT_EQ(PrivacyServiceMock::Huks().generates, 0U);
    EXPECT_TRUE(output.Intact());

    PrivacyServiceMock::ResetMocks();
    PrivacyServiceMock::Huks().existResult = HKS_ERROR_NOT_EXIST;
    EXPECT_EQ(AssetGenPrivacyTarget(CALLER_UID, &request, &output.buffer_), PRIVACY_PROTOCOL_SUCCESS);
    EXPECT_EQ(PrivacyServiceMock::Huks().exists, 1U);
    EXPECT_EQ(PrivacyServiceMock::Huks().generates, 1U);
    EXPECT_GT(output.buffer_.size, 0U);
    EXPECT_FALSE(output.Intact());
}

/**
 * @tc.name: GenTargetRejectsInsufficientOutputCapacity
 * @tc.desc: Prepare the root key first, then reject a reply buffer smaller than the encoded target.
 * @tc.type: FUNC
 */
HWTEST_F(PrivacySaTest, GenTargetRejectsInsufficientOutputCapacity, TestSize.Level2)
{
    const auto element = ElementData();
    auto request = TargetRequest(element);
    OutputBuffer output(1);
    EXPECT_EQ(AssetGenPrivacyTarget(CALLER_UID, &request, &output.buffer_), PRIVACY_PROTOCOL_CODEC_ERROR);
    EXPECT_EQ(output.buffer_.size, 1U);
    EXPECT_TRUE(output.Intact());
    EXPECT_EQ(PrivacyServiceMock::Huks().exists, 1U);
}

/**
 * @tc.name: GenTargetWritesDeterministicResult
 * @tc.desc: Encode the same target into the caller storage and report the used length.
 * @tc.type: FUNC
 */
HWTEST_F(PrivacySaTest, GenTargetWritesDeterministicResult, TestSize.Level1)
{
    const auto element = ElementData();
    auto request = TargetRequest(element);
    OutputBuffer first(MAX_TARGET_RESULT_BYTES);
    OutputBuffer second(MAX_TARGET_RESULT_BYTES);
    ASSERT_EQ(AssetGenPrivacyTarget(CALLER_UID, &request, &first.buffer_), PRIVACY_PROTOCOL_SUCCESS);
    ASSERT_EQ(AssetGenPrivacyTarget(CALLER_UID, &request, &second.buffer_), PRIVACY_PROTOCOL_SUCCESS);
    EXPECT_GT(first.buffer_.size, 0U);
    EXPECT_LE(first.buffer_.size, MAX_TARGET_RESULT_BYTES);
    EXPECT_EQ(first.buffer_.size, second.buffer_.size);
    EXPECT_EQ(first.Written(), second.Written());
}

/**
 * @tc.name: DecryptRejectsInvalidBuffers
 * @tc.desc: Reject a null request, a null reply, a reply without storage and a short plaintext buffer.
 * @tc.type: FUNC
 */
HWTEST_F(PrivacySaTest, DecryptRejectsInvalidBuffers, TestSize.Level2)
{
    const Bytes ciphertext{ELEMENT_BYTE};
    auto request = DecryptRequest(ciphertext);
    OutputBuffer output(MAX_DECRYPT_RESULT_BYTES);
    EXPECT_EQ(AssetDecryptPrivacyCiphertext(CALLER_UID, nullptr, &output.buffer_), PRIVACY_PROTOCOL_INVALID_ARGUMENT);
    EXPECT_EQ(AssetDecryptPrivacyCiphertext(CALLER_UID, &request, nullptr), PRIVACY_PROTOCOL_INVALID_ARGUMENT);
    PrivacyBuffer missing{nullptr, MAX_DECRYPT_RESULT_BYTES};
    EXPECT_EQ(AssetDecryptPrivacyCiphertext(CALLER_UID, &request, &missing), PRIVACY_PROTOCOL_INVALID_ARGUMENT);
    PrivacyBuffer shortOutput{output.storage_.data(), MAX_DECRYPT_RESULT_BYTES - 1};
    EXPECT_EQ(AssetDecryptPrivacyCiphertext(CALLER_UID, &request, &shortOutput), PRIVACY_PROTOCOL_INVALID_ARGUMENT);
    EXPECT_TRUE(output.Intact());
}

/**
 * @tc.name: DecryptRejectsMalformedCiphertextAndProtocol
 * @tc.desc: Reject an empty or null ciphertext view and the same protocol contract as generation.
 * @tc.type: FUNC
 */
HWTEST_F(PrivacySaTest, DecryptRejectsMalformedCiphertextAndProtocol, TestSize.Level2)
{
    const Bytes ciphertext{ELEMENT_BYTE};
    OutputBuffer output(MAX_DECRYPT_RESULT_BYTES);
    auto empty = DecryptRequest(ciphertext);
    empty.ciphertext.size = 0;
    EXPECT_EQ(AssetDecryptPrivacyCiphertext(CALLER_UID, &empty, &output.buffer_), PRIVACY_PROTOCOL_INVALID_ARGUMENT);
    auto nullElement = DecryptRequest(ciphertext);
    nullElement.ciphertext.data = nullptr;
    EXPECT_EQ(AssetDecryptPrivacyCiphertext(CALLER_UID, &nullElement, &output.buffer_),
              PRIVACY_PROTOCOL_INVALID_ARGUMENT);

    auto badSize = DecryptRequest(ciphertext, 3);
    EXPECT_EQ(AssetDecryptPrivacyCiphertext(CALLER_UID, &badSize, &output.buffer_), PRIVACY_PROTOCOL_INVALID_ARGUMENT);
    auto badType = DecryptRequest(ciphertext, SIZE_512_VALUE, 2);
    EXPECT_EQ(AssetDecryptPrivacyCiphertext(CALLER_UID, &badType, &output.buffer_), PRIVACY_PROTOCOL_INVALID_ARGUMENT);
    auto unsupported = DecryptRequest(ciphertext, SIZE_512_VALUE, 1);
    EXPECT_EQ(AssetDecryptPrivacyCiphertext(CALLER_UID, &unsupported, &output.buffer_),
              PRIVACY_PROTOCOL_INVALID_ARGUMENT);
    EXPECT_TRUE(output.Intact());
}

/**
 * @tc.name: DecryptPropagatesIdentityAndRootKeyFailures
 * @tc.desc: Propagate trust boundary failures and never create a root key for decryption.
 * @tc.type: FUNC
 */
HWTEST_F(PrivacySaTest, DecryptPropagatesIdentityAndRootKeyFailures, TestSize.Level2)
{
    const Bytes ciphertext{ELEMENT_BYTE};
    auto request = DecryptRequest(ciphertext);
    OutputBuffer output(MAX_DECRYPT_RESULT_BYTES);
    PrivacyServiceMock::Platform().accountStatus = -1;
    EXPECT_EQ(AssetDecryptPrivacyCiphertext(CALLER_UID, &request, &output.buffer_), PRIVACY_PROTOCOL_INTERNAL_ERROR);
    EXPECT_EQ(PrivacyServiceMock::Huks().exists, 0U);

    PrivacyServiceMock::ResetMocks();
    PrivacyServiceMock::Huks().existResult = HKS_ERROR_NOT_EXIST;
    EXPECT_EQ(AssetDecryptPrivacyCiphertext(CALLER_UID, &request, &output.buffer_), PRIVACY_PROTOCOL_CRYPTO_ERROR);
    EXPECT_EQ(PrivacyServiceMock::Huks().exists, 1U);
    EXPECT_EQ(PrivacyServiceMock::Huks().generates, 0U);
    EXPECT_TRUE(output.Intact());
}

/**
 * @tc.name: DecryptRejectsTamperedCiphertext
 * @tc.desc: Report a crypto failure for a ciphertext the backend cannot deserialize and keep the reply intact.
 * @tc.type: FUNC
 */
HWTEST_F(PrivacySaTest, DecryptRejectsTamperedCiphertext, TestSize.Level2)
{
    const Bytes tampered{ELEMENT_BYTE};
    auto request = DecryptRequest(tampered);
    OutputBuffer output(MAX_DECRYPT_RESULT_BYTES);
    EXPECT_EQ(AssetDecryptPrivacyCiphertext(CALLER_UID, &request, &output.buffer_), PRIVACY_PROTOCOL_CRYPTO_ERROR);
    EXPECT_EQ(output.buffer_.size, MAX_DECRYPT_RESULT_BYTES);
    EXPECT_TRUE(output.Intact());
}

/**
 * @tc.name: DecryptRoundTripsGeneratedBatch
 * @tc.desc: Generate a target, evaluate one batch and decrypt it back into the caller plaintext storage.
 * @tc.type: FUNC
 */
HWTEST_F(PrivacySaTest, DecryptRoundTripsGeneratedBatch, TestSize.Level1)
{
    const auto element = ElementData();
    auto targetRequest = TargetRequest(element);
    OutputBuffer target(MAX_TARGET_RESULT_BYTES);
    ASSERT_EQ(AssetGenPrivacyTarget(CALLER_UID, &targetRequest, &target.buffer_), PRIVACY_PROTOCOL_SUCCESS);
    const Bytes privacyTarget(target.storage_.begin(), target.storage_.begin() + target.buffer_.size);

    const OHOS::Security::PrivacyComputation::PrivacyProtocol protocol{
        DataSetSize::SIZE_512, ProtocolType::PSI_PROTOCOL};
    const Element searchElement{element, HashAlg::SHA256, std::nullopt};
    PrivacySearchResult search;
    ASSERT_EQ(PrivacySearch(privacyTarget, {searchElement}, protocol, search), PRIVACY_PROTOCOL_SUCCESS);
    ASSERT_EQ(search.resultCipherText.size(), 1U);

    OutputBuffer plaintext(MAX_DECRYPT_RESULT_BYTES);
    auto decryptRequest = DecryptRequest(search.resultCipherText.front());
    ASSERT_EQ(AssetDecryptPrivacyCiphertext(CALLER_UID, &decryptRequest, &plaintext.buffer_),
              PRIVACY_PROTOCOL_SUCCESS);
    EXPECT_EQ(plaintext.buffer_.size, MAX_DECRYPT_RESULT_BYTES);
    EXPECT_FALSE(plaintext.Intact());
}
} // namespace