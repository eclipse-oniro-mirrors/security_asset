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

#include "napi_host.h"
#include "host_faults.h"
#include "privacy_computation_napi_common.h"
#include "privacy_computation_napi_loader.h"
#include "privacy_request.h"
#include "hks_error_code.h"
#include "privacy_client.h"
#include "he_key_deriver.h"
#include "huks_seed_deriver.h"
#include "provider_registry.h"
#include "hifhe_adapter.h"
#include "protocol_mapper.h"
#include "soft_he_engine.h"
#include <new>
#include <limits>
#include <cstring>
#include <cstdlib>

namespace {
using namespace testing::ext;
using namespace OHOS::Security::PrivacyComputation;
using namespace OHOS::Security::PrivacyComputation::internal;
using PrivacyHost::State;
constexpr uint8_t TARGET_BYTE = 0x45;

class PrivacyBoundaryTest : public testing::Test {
public:
    void SetUp() override
    {
        PrivacyHost::Reset();
        auto provider = std::shared_ptr<HuksSeedDeriver>(new (std::nothrow) HuksSeedDeriver());
        ASSERT_NE(provider, nullptr);
        SetHeSeedDeriver(provider);
        SetHashProvider(nullptr);
        SetRandomSource(nullptr);
        SetPirValueCrypto(nullptr);
        SetHEEngine(nullptr);
    }
    napi_value Protocol(bool pir = false)
    {
        auto result = PrivacyHost::Value(&env_);
        result->properties["dataSetSize"] =
            PrivacyHost::Number(&env_, static_cast<uint32_t>(pir ? DataSetSize::SIZE_256 : DataSetSize::SIZE_512));
        result->properties["protocolType"] = PrivacyHost::Number(
            &env_, static_cast<uint32_t>(pir ? ProtocolType::PIR_PROTOCOL : ProtocolType::PSI_PROTOCOL));
        return result;
    }
    napi_value Target()
    {
        auto result = PrivacyHost::Value(&env_);
        result->properties["elemData"] =
            PrivacyHost::Bytes(&env_, Bytes(kDefaultCompareBits / kBitsPerByte, TARGET_BYTE));
        result->properties["hashAlg"] = PrivacyHost::Number(&env_, 1);
        return result;
    }
    napi_value Invoke(const char *name, std::vector<napi_value> args)
    {
        auto promise = PrivacyHost::Call(&env_, name, std::move(args));
        PrivacyHost::Drain(&env_);
        return promise;
    }
    napi_env__ env_;
};

HWTEST_F(PrivacyBoundaryTest, NapiPsiAndPirRecoverThroughSa, TestSize.Level1)
{
    for (bool pir : {false, true}) {
        auto protocol = Protocol(pir);
        auto generated = Invoke("genPrivacyTarget", {Target(), protocol});
        ASSERT_NE(generated, nullptr);
        ASSERT_TRUE(generated->settled);
        ASSERT_FALSE(generated->rejected);
        auto element = PrivacyHost::Value(&env_);
        element->properties["elemKey"] =
            PrivacyHost::Bytes(&env_, Bytes(kDefaultCompareBits / kBitsPerByte, TARGET_BYTE));
        element->properties["hashAlg"] = PrivacyHost::Number(&env_, 1);
        if (pir) {
            element->properties["elemValue"] = PrivacyHost::Bytes(&env_, {0, 0xFF, 0x45});
        }
        auto search = Invoke("privacySearch", {generated->result, PrivacyHost::Array(&env_, {element}), protocol});
        ASSERT_NE(search, nullptr);
        ASSERT_FALSE(search->rejected);
        ASSERT_NE(search->result->properties.count("resultCipherText"), 0U);
        auto result = Invoke("getSearchResult", {search->result, protocol});
        ASSERT_NE(result, nullptr);
        ASSERT_FALSE(result->rejected);
        EXPECT_TRUE(result->result->properties.at("matchedResult")->boolean);
        if (pir) {
            auto values = result->result->properties.at("attachedValues");
            ASSERT_EQ(values->elements.size(), 1U);
            EXPECT_EQ(values->elements[0]->buffer->storage, (Bytes{0, 0xFF, 0x45}));
        }
    }
    EXPECT_EQ(env_.deletedWorks, 6U);
}

HWTEST_F(PrivacyBoundaryTest, NapiRejectsMissingArgumentsAndMalformedObjects, TestSize.Level2)
{
    for (const auto name : {"genPrivacyTarget", "privacySearch", "getSearchResult"}) {
        auto result = Invoke(name, {});
        ASSERT_NE(result, nullptr);
        ASSERT_TRUE(result->rejected);
        EXPECT_EQ(result->result->properties.at("code")->number, PRIVACY_COMPUTATION_INVALID_ARGUMENT);
    }
    for (auto value : {PrivacyHost::Value(&env_), PrivacyHost::Number(&env_, 1)}) {
        auto result = Invoke("genPrivacyTarget", {value, Protocol()});
        ASSERT_TRUE(result->rejected);
    }
}

HWTEST_F(PrivacyBoundaryTest, NapiIgnoresExtraArguments, TestSize.Level2)
{
    auto extra = PrivacyHost::Number(&env_, 1);
    auto result = Invoke("genPrivacyTarget", {Target(), Protocol(), extra});
    ASSERT_NE(result, nullptr);
    ASSERT_TRUE(result->settled);
    EXPECT_FALSE(result->rejected);
}

HWTEST_F(PrivacyBoundaryTest, NumericAndEnumBoundariesAreChecked, TestSize.Level2)
{
    for (double invalid :
         {-1.0, 1.5, 4294967296.0, std::numeric_limits<double>::infinity(), std::numeric_limits<double>::quiet_NaN()}) {
        auto target = Target();
        target->properties["hashAlg"] = PrivacyHost::Number(&env_, invalid);
        EXPECT_TRUE(Invoke("genPrivacyTarget", {target, Protocol()})->rejected);
    }
    for (uint32_t invalid : {3U, 255U}) {
        auto protocol = Protocol();
        protocol->properties["dataSetSize"] = PrivacyHost::Number(&env_, invalid);
        EXPECT_TRUE(Invoke("genPrivacyTarget", {Target(), protocol})->rejected);
    }
    auto target = Target();
    target->properties["hashAlg"] = PrivacyHost::Number(&env_, 4);
    EXPECT_TRUE(Invoke("genPrivacyTarget", {target, Protocol()})->rejected);
    target = Target();
    target->properties["hashAlg"] = PrivacyHost::Value(&env_, napi_string);
    EXPECT_TRUE(Invoke("genPrivacyTarget", {target, Protocol()})->rejected);
}

HWTEST_F(PrivacyBoundaryTest, ByteArrayBoundariesAndOptionalHashes, TestSize.Level2)
{
    for (const auto size : {32U, 48U, 64U}) {
        auto target = Target();
        target->properties.erase("hashAlg");
        target->properties["elemData"] = PrivacyHost::Bytes(&env_, Bytes(size, TARGET_BYTE));
        EXPECT_FALSE(Invoke("genPrivacyTarget", {target, Protocol()})->rejected);
    }
    for (uint32_t hash = 1; hash <= 3; ++hash) {
        auto target = Target();
        target->properties["hashAlg"] = PrivacyHost::Number(&env_, hash);
        EXPECT_FALSE(Invoke("genPrivacyTarget", {target, Protocol()})->rejected);
    }
    auto target = Target();
    target->properties.erase("hashAlg");
    target->properties["elemData"] = PrivacyHost::Bytes(&env_, Bytes(33, TARGET_BYTE));
    auto invalidDigest = Invoke("genPrivacyTarget", {target, Protocol()});
    ASSERT_TRUE(invalidDigest->rejected);
    EXPECT_EQ(invalidDigest->result->properties.at("code")->number, PRIVACY_COMPUTATION_INVALID_ARGUMENT);
    target->properties["hashAlg"] = PrivacyHost::Number(&env_, HASH_ALG_SHA256);
    target->properties["elemData"] = PrivacyHost::Bytes(&env_, Bytes(1024, TARGET_BYTE));
    EXPECT_FALSE(Invoke("genPrivacyTarget", {target, Protocol()})->rejected);
    target->properties["elemData"] = PrivacyHost::Bytes(&env_, Bytes(1025, TARGET_BYTE));
    auto overlongTarget = Invoke("genPrivacyTarget", {target, Protocol()});
    ASSERT_TRUE(overlongTarget->rejected);
    EXPECT_EQ(overlongTarget->result->properties.at("code")->number, PRIVACY_COMPUTATION_INVALID_ARGUMENT);
    for (uint32_t mode = 0; mode < 3; ++mode) {
        auto bytes = PrivacyHost::Bytes(&env_, {1});
        if (mode == 0) {
            bytes->typed = false;
        }
        if (mode == 1) {
            bytes->typedKind = napi_int32_array;
        }
        if (mode == 2) {
            bytes->storage.clear();
        }
        target->properties["elemData"] = bytes;
        EXPECT_TRUE(Invoke("genPrivacyTarget", {target, Protocol()})->rejected);
    }
}

HWTEST_F(PrivacyBoundaryTest, ParseSearchArraysAndValueArrays, TestSize.Level2)
{
    std::vector<Element> elements;
    constexpr auto pir = ProtocolType::PIR_PROTOCOL;
    EXPECT_NE(NapiGetProperty(&env_, PrivacyHost::Value(&env_), elements, pir), napi_ok);
    env_.exception = nullptr;
    auto missing = PrivacyHost::Value(&env_);
    EXPECT_NE(NapiGetProperty(&env_, PrivacyHost::Array(&env_, {missing}), elements, pir), napi_ok);
    env_.exception = nullptr;
    PrivacySearchResult result;
    auto object = PrivacyHost::Value(&env_);
    object->properties["resultCipherText"] = PrivacyHost::Array(&env_, {PrivacyHost::Bytes(&env_, {1, 2})});
    object->properties["valueCipherText"] = PrivacyHost::Array(&env_, {PrivacyHost::Bytes(&env_, {})});
    ASSERT_EQ(NapiGetProperty(&env_, object, result, pir), napi_ok);
    EXPECT_EQ(result.resultCipherText, (std::vector<Bytes>{{1, 2}}));
    ASSERT_TRUE(result.valueCipherText.has_value());
    EXPECT_TRUE(result.valueCipherText->front().empty());
    object->properties["valueCipherText"] = PrivacyHost::Number(&env_, 1);
    EXPECT_NE(NapiGetProperty(&env_, object, result, pir), napi_ok);
}

HWTEST_F(PrivacyBoundaryTest, PirRequiresValueAndRejectsInvalidKeyLength, TestSize.Level2)
{
    auto protocol = Protocol(true);
    auto generated = Invoke("genPrivacyTarget", {Target(), protocol});
    ASSERT_FALSE(generated->rejected);
    auto element = PrivacyHost::Value(&env_);
    element->properties["hashAlg"] = PrivacyHost::Number(&env_, HASH_ALG_SHA256);
    element->properties["elemKey"] = Target()->properties.at("elemData");
    auto elements = PrivacyHost::Array(&env_, {element});
    auto missingValue = Invoke("privacySearch", {generated->result, elements, protocol});
    ASSERT_TRUE(missingValue->rejected);
    EXPECT_EQ(missingValue->result->properties.at("code")->number, 24000018);

    element->properties["elemValue"] = PrivacyHost::Bytes(&env_, {});
    for (const auto size : {0U, 1025U}) {
        element->properties["elemKey"] = PrivacyHost::Bytes(&env_, Bytes(size, TARGET_BYTE));
        auto invalidKey = Invoke("privacySearch", {generated->result, elements, protocol});
        ASSERT_TRUE(invalidKey->rejected);
        EXPECT_EQ(invalidKey->result->properties.at("code")->number, PRIVACY_COMPUTATION_INVALID_ARGUMENT);
    }
    element->properties["elemKey"] = PrivacyHost::Bytes(&env_, Bytes(1024, TARGET_BYTE));
    EXPECT_FALSE(Invoke("privacySearch", {generated->result, elements, protocol})->rejected);
}

HWTEST_F(PrivacyBoundaryTest, IntersectionIgnoresValuesAndReadsPirResults, TestSize.Level2)
{
    auto intersection = Protocol();
    auto pir = Protocol(true);
    auto generated = Invoke("genPrivacyTarget", {Target(), intersection});
    ASSERT_FALSE(generated->rejected);
    auto element = PrivacyHost::Value(&env_);
    element->properties["hashAlg"] = PrivacyHost::Number(&env_, HASH_ALG_SHA256);
    element->properties["elemKey"] = Target()->properties.at("elemData");
    element->properties["elemValue"] = PrivacyHost::Number(&env_, 1);
    auto elements = PrivacyHost::Array(&env_, {element});
    auto intersectionSearch = Invoke("privacySearch", {generated->result, elements, intersection});
    ASSERT_FALSE(intersectionSearch->rejected);
    EXPECT_EQ(intersectionSearch->result->properties.count("valueCipherText"), 0U);
    auto wrongProtocol = Invoke("getSearchResult", {intersectionSearch->result, pir});
    ASSERT_TRUE(wrongProtocol->rejected);
    EXPECT_EQ(wrongProtocol->result->properties.at("code")->number, PRIVACY_COMPUTATION_CRYPTO_ERROR);

    intersectionSearch->result->properties["valueCipherText"] = PrivacyHost::Number(&env_, 1);
    auto extraValue = Invoke("getSearchResult", {intersectionSearch->result, intersection});
    ASSERT_FALSE(extraValue->rejected);
    EXPECT_TRUE(extraValue->result->properties.at("matchedResult")->boolean);

    element->properties["elemValue"] = PrivacyHost::Bytes(&env_, {TARGET_BYTE});
    auto pirSearch = Invoke("privacySearch", {generated->result, elements, pir});
    ASSERT_FALSE(pirSearch->rejected);
    ASSERT_EQ(pirSearch->result->properties.count("valueCipherText"), 1U);
    auto mixedProtocol = Invoke("getSearchResult", {pirSearch->result, intersection});
    ASSERT_FALSE(mixedProtocol->rejected);
    EXPECT_TRUE(mixedProtocol->result->properties.at("matchedResult")->boolean);
}

HWTEST_F(PrivacyBoundaryTest, InvalidArgumentsAndTamperedCiphertextReturnDifferentCodes, TestSize.Level2)
{
    auto protocol = Protocol(true);
    auto unsupported = Protocol();
    unsupported->properties["protocolType"] =
        PrivacyHost::Number(&env_, static_cast<uint32_t>(ProtocolType::PIR_PROTOCOL));
    auto invalidProtocol = Invoke("genPrivacyTarget", {Target(), unsupported});
    ASSERT_TRUE(invalidProtocol->rejected);
    EXPECT_EQ(invalidProtocol->result->properties.at("code")->number, PRIVACY_COMPUTATION_INVALID_ARGUMENT);

    auto result = PrivacyHost::Value(&env_);
    result->properties["resultCipherText"] = PrivacyHost::Array(&env_, {});
    auto empty = Invoke("getSearchResult", {result, protocol});
    ASSERT_TRUE(empty->rejected);
    EXPECT_EQ(empty->result->properties.at("code")->number, PRIVACY_COMPUTATION_INVALID_ARGUMENT);

    result->properties["resultCipherText"] = PrivacyHost::Array(&env_, {PrivacyHost::Bytes(&env_, {TARGET_BYTE})});
    auto malformed = Invoke("getSearchResult", {result, protocol});
    ASSERT_TRUE(malformed->rejected);
    EXPECT_EQ(malformed->result->properties.at("code")->number, PRIVACY_COMPUTATION_CRYPTO_ERROR);
}

HWTEST_F(PrivacyBoundaryTest, AsyncSetupAndCompletionFailuresReleaseWork, TestSize.Level2)
{
    for (const auto operation : {"cb_info", "create_work", "queue_work"}) {
        PrivacyHost::Reset();
        State().failAt = operation;
        const auto deleted = env_.deletedWorks;
        auto promise = Invoke("genPrivacyTarget", {Target(), Protocol()});
        ASSERT_NE(promise, nullptr) << operation;
        EXPECT_TRUE(promise->rejected) << operation;
        EXPECT_TRUE(env_.queued.empty());
        EXPECT_EQ(env_.deletedWorks - deleted, std::strcmp(operation, "queue_work") == 0 ? 1U : 0U);
    }
    PrivacyHost::Reset();
    env_.completion = napi_cancelled;
    EXPECT_TRUE(Invoke("genPrivacyTarget", {Target(), Protocol()})->rejected);
    env_.completion = napi_ok;
    auto promise = PrivacyHost::Call(&env_, "genPrivacyTarget", {Target(), Protocol()});
    State().failAt = "create_buffer";
    PrivacyHost::Drain(&env_);
    EXPECT_TRUE(promise->rejected);
}

HWTEST_F(PrivacyBoundaryTest, GetterExceptionIsPreservedAndErrorsAreMapped, TestSize.Level2)
{
    auto original = PrivacyHost::Value(&env_);
    env_.exception = original;
    EXPECT_EQ(ThrowJsError(&env_, 401, "ignored"), napi_pending_exception);
    auto promise = CreateRejectedPromise(&env_, 401, "ignored");
    ASSERT_NE(promise, nullptr);
    EXPECT_EQ(promise->result, original);
    EXPECT_EQ(env_.exception, nullptr);
    for (const auto code : {PRIVACY_PROTOCOL_SUCCESS, PRIVACY_PROTOCOL_INVALID_ARGUMENT, PRIVACY_PROTOCOL_CODEC_ERROR,
                            PRIVACY_PROTOCOL_HASH_ERROR, PRIVACY_PROTOCOL_RANDOM_ERROR, PRIVACY_PROTOCOL_CRYPTO_ERROR,
                            PRIVACY_PROTOCOL_UNSUPPORTED_PROTOCOL, PRIVACY_PROTOCOL_INCOMPATIBLE_HE_PARAMETERS,
                            PRIVACY_PROTOCOL_HE_ERROR, PRIVACY_PROTOCOL_INTERNAL_ERROR}) {
        const auto mapped = MapProtocolError(code);
        EXPECT_NE(GetErrorMessage(mapped), nullptr);
        EXPECT_EQ(mapped == 0, code == 0);
    }
    EXPECT_EQ(MapProtocolError(PRIVACY_PROTOCOL_BACKEND_UNAVAILABLE), PRIVACY_COMPUTATION_UNAVAILABLE);
    for (const auto code : {PRIVACY_COMPUTATION_OUT_OF_MEMORY, PRIVACY_COMPUTATION_ACCOUNT_ERROR}) {
        EXPECT_NE(GetErrorMessage(code), nullptr);
    }
    napi_value property = nullptr;
    EXPECT_EQ(NapiGetNamedProperty(&env_, nullptr, "elemData", property), napi_invalid_arg);
    ASSERT_NE(env_.exception, nullptr);
    EXPECT_EQ(env_.exception->properties.at("code")->number, PRIVACY_COMPUTATION_INVALID_ARGUMENT);
}

HWTEST_F(PrivacyBoundaryTest, SaValidatesPointersIdentityAndOutputCapacity, TestSize.Level2)
{
    Bytes storage(MAX_TARGET_RESULT_BYTES);
    PrivacyBuffer output{storage.data(), static_cast<uint32_t>(storage.size())};
    Bytes element(8, 0x45);
    PrivacyTargetRequest input{{2, 0}, 1, {element.data(), static_cast<uint32_t>(element.size())}};
    EXPECT_EQ(AssetGenPrivacyTarget(1, nullptr, &output), PRIVACY_PROTOCOL_INVALID_ARGUMENT);
    EXPECT_EQ(AssetGenPrivacyTarget(1, &input, nullptr), PRIVACY_PROTOCOL_INVALID_ARGUMENT);
    EXPECT_EQ(AssetGenPrivacyTarget(UINT32_MAX, &input, &output), PRIVACY_PROTOCOL_INVALID_ARGUMENT);
    State().accountStatus = -1;
    EXPECT_EQ(AssetGenPrivacyTarget(1, &input, &output), PRIVACY_PROTOCOL_INTERNAL_ERROR);
    State().accountStatus = 0;
    State().userId = -1;
    EXPECT_EQ(AssetGenPrivacyTarget(1, &input, &output), PRIVACY_PROTOCOL_INTERNAL_ERROR);
    State().userId = 100;
    output.size = 1;
    EXPECT_EQ(AssetGenPrivacyTarget(1, &input, &output), PRIVACY_PROTOCOL_CODEC_ERROR);
    output.size = static_cast<uint32_t>(storage.size());
    input.hashAlg = UINT32_MAX;
    EXPECT_EQ(AssetGenPrivacyTarget(1, &input, &output), PRIVACY_PROTOCOL_INVALID_ARGUMENT);
    input.hashAlg = 1;
    input.protocol.dataSetSize = UINT32_MAX;
    EXPECT_EQ(AssetGenPrivacyTarget(1, &input, &output), PRIVACY_PROTOCOL_INVALID_ARGUMENT);
    input.protocol = {2, 0};
    input.element.data = nullptr;
    EXPECT_EQ(AssetGenPrivacyTarget(1, &input, &output), PRIVACY_PROTOCOL_INVALID_ARGUMENT);
    PrivacyDecryptRequest request{{2, 0}, {element.data(), 0}};
    EXPECT_EQ(AssetDecryptPrivacyCiphertext(1, nullptr, &output), PRIVACY_PROTOCOL_INVALID_ARGUMENT);
    EXPECT_EQ(AssetDecryptPrivacyCiphertext(1, &request, &output), PRIVACY_PROTOCOL_INVALID_ARGUMENT);
}

HWTEST_F(PrivacyBoundaryTest, SaPropagatesHuksAndHeFailuresWithoutCommittingOutput, TestSize.Level2)
{
    for (const auto failure : {"New", "SetPara", "KeyGen", "Encode", "Encrypt", "SerializeQuery", "Serialize"}) {
        PrivacyHost::Reset();
        State().failAt = failure;
        Bytes output{0x99};
        EXPECT_NE(GenPrivacyTargetRemote(
                      {Bytes(kDefaultCompareBits / kBitsPerByte, TARGET_BYTE), HashAlg::SHA256},
                      {DataSetSize::SIZE_512, ProtocolType::PSI_PROTOCOL}, output),
                  PRIVACY_PROTOCOL_SUCCESS);
        EXPECT_EQ(output, (Bytes{0x99}));
    }
    PrivacyHost::Reset();
    State().huksInitStatus = -1;
    EXPECT_TRUE(Invoke("genPrivacyTarget", {Target(), Protocol()})->rejected);
    PrivacyHost::Reset();
    State().keyExistsStatus = -1;
    EXPECT_TRUE(Invoke("genPrivacyTarget", {Target(), Protocol()})->rejected);
}

/*
 * @tc.name: SaDecryptRejectsInvalidInputsAndUnavailableKey
 * @tc.desc: Reject invalid IPC buffers, protocol and caller information before writing plaintext.
 * @tc.type: FUNC
 */
HWTEST_F(PrivacyBoundaryTest, SaDecryptRejectsInvalidInputsAndUnavailableKey, TestSize.Level2)
{
    constexpr uint32_t UID = 20010001;
    const OHOS::Security::PrivacyComputation::PrivacyProtocol protocol{};
    Bytes ciphertext;
    ASSERT_EQ(GenPrivacyTargetRemote({Bytes{TARGET_BYTE}, HashAlg::SHA256}, protocol, ciphertext),
        PRIVACY_PROTOCOL_SUCCESS);
    const Bytes sentinel(MAX_DECRYPT_RESULT_BYTES, 0x99);
    Bytes plaintext = sentinel;
    PrivacyBuffer output{plaintext.data(), MAX_DECRYPT_RESULT_BYTES};
    const PrivacyDecryptRequest request{{2, 0}, {ciphertext.data(), static_cast<uint32_t>(ciphertext.size())}};

    EXPECT_EQ(AssetDecryptPrivacyCiphertext(UID, &request, nullptr), PRIVACY_PROTOCOL_INVALID_ARGUMENT);
    PrivacyBuffer missingOutput{nullptr, MAX_DECRYPT_RESULT_BYTES};
    EXPECT_EQ(AssetDecryptPrivacyCiphertext(UID, &request, &missingOutput), PRIVACY_PROTOCOL_INVALID_ARGUMENT);
    PrivacyBuffer shortOutput{plaintext.data(), MAX_DECRYPT_RESULT_BYTES - 1};
    EXPECT_EQ(AssetDecryptPrivacyCiphertext(UID, &request, &shortOutput), PRIVACY_PROTOCOL_INVALID_ARGUMENT);
    auto invalid = request;
    invalid.ciphertext.data = nullptr;
    EXPECT_EQ(AssetDecryptPrivacyCiphertext(UID, &invalid, &output), PRIVACY_PROTOCOL_INVALID_ARGUMENT);
    invalid = request;
    invalid.protocol.protocolType = UINT32_MAX;
    EXPECT_EQ(AssetDecryptPrivacyCiphertext(UID, &invalid, &output), PRIVACY_PROTOCOL_INVALID_ARGUMENT);
    EXPECT_EQ(AssetDecryptPrivacyCiphertext(UINT32_MAX, &request, &output), PRIVACY_PROTOCOL_INVALID_ARGUMENT);
    State().keyExistsStatus = HKS_ERROR_NOT_EXIST;
    EXPECT_EQ(AssetDecryptPrivacyCiphertext(UID, &request, &output), PRIVACY_PROTOCOL_CRYPTO_ERROR);
    State().keyExistsStatus = HKS_SUCCESS;
    EXPECT_EQ(plaintext, sentinel);
    EXPECT_EQ(output.size, MAX_DECRYPT_RESULT_BYTES);
    EXPECT_EQ(AssetDecryptPrivacyCiphertext(UID, &request, &output), PRIVACY_PROTOCOL_SUCCESS);
    EXPECT_NE(plaintext, sentinel);
}

HWTEST_F(PrivacyBoundaryTest, DrbgInitializationStatus, TestSize.Level2)
{
    const char *mode = std::getenv("PRIVACY_TEST_DRBG");
    const bool failed = mode != nullptr && std::strcmp(mode, "failure") == 0;
    HifheAdapter adapter;
    EXPECT_EQ(adapter.InitializeEvaluation(ProtocolParams{}),
              failed ? PRIVACY_PROTOCOL_HE_ERROR : PRIVACY_PROTOCOL_SUCCESS);
}

/*
 * @tc.name: HeInitializationCanRetryAfterBackendFailure
 * @tc.desc: Release a failed context so the same adapter can initialize again.
 * @tc.type: FUNC
 */
HWTEST_F(PrivacyBoundaryTest, HeInitializationCanRetryAfterBackendFailure, TestSize.Level2)
{
    for (const auto occurrence : {1U, 2U, 3U}) {
        PrivacyHost::Reset();
        State().failAt = "Ctrl";
        State().failOccurrence = occurrence;
        HifheAdapter adapter;
        EXPECT_EQ(adapter.InitializeKeyed(ProtocolParams{}, HeSeed{}), PRIVACY_PROTOCOL_HE_ERROR);
        PrivacyHost::Reset();
        EXPECT_EQ(adapter.InitializeKeyed(ProtocolParams{}, HeSeed{}), PRIVACY_PROTOCOL_SUCCESS);
    }
    PrivacyHost::Reset();
    State().degree = 1024;
    HifheAdapter adapter;
    EXPECT_EQ(adapter.InitializeEvaluation(ProtocolParams{}), PRIVACY_PROTOCOL_HE_ERROR);
    PrivacyHost::Reset();
    EXPECT_EQ(adapter.InitializeEvaluation(ProtocolParams{}), PRIVACY_PROTOCOL_SUCCESS);
}

/*
 * @tc.name: HeDecryptDoesNotCommitMalformedBackendOutput
 * @tc.desc: Preserve decoded output on backend failure, wrong slot count, or out-of-field values.
 * @tc.type: FUNC
 */
HWTEST_F(PrivacyBoundaryTest, HeDecryptDoesNotCommitMalformedBackendOutput, TestSize.Level2)
{
    const SoftHeEngine engine;
    const ProtocolParams params;
    const HeSeed seed;
    Bytes ciphertext;
    ASSERT_EQ(engine.Encrypt(Slots(params.polyModulusDegree, 1), params, seed, ciphertext), PRIVACY_PROTOCOL_SUCCESS);
    const Slots sentinel{7};
    auto decoded = sentinel;
    EXPECT_EQ(engine.Decrypt({}, params, seed, decoded), PRIVACY_PROTOCOL_INVALID_ARGUMENT);
    for (const auto stage : {"Decrypt", "Decode"}) {
        State().failAt = stage;
        EXPECT_EQ(engine.Decrypt(ciphertext, params, seed, decoded), PRIVACY_PROTOCOL_CRYPTO_ERROR);
        EXPECT_EQ(decoded, sentinel);
    }
    PrivacyHost::Reset();
    State().decodeCount = 1;
    EXPECT_EQ(engine.Decrypt(ciphertext, params, seed, decoded), PRIVACY_PROTOCOL_CRYPTO_ERROR);
    PrivacyHost::Reset();
    State().overrideDecodeFirst = true;
    State().decodeFirst = params.plainModulus;
    EXPECT_EQ(engine.Decrypt(ciphertext, params, seed, decoded), PRIVACY_PROTOCOL_CRYPTO_ERROR);
    EXPECT_EQ(decoded, sentinel);
}

HWTEST_F(PrivacyBoundaryTest, EachBatchImportsOnceAndExportsOnlyAfterEvaluation, TestSize.Level1)
{
    const std::vector<OHOS::Security::PrivacyComputation::PrivacyProtocol> protocols{
        {DataSetSize::SIZE_512, ProtocolType::PSI_PROTOCOL},
        {DataSetSize::SIZE_256, ProtocolType::PIR_PROTOCOL},
        {DataSetSize::SIZE_128, ProtocolType::PIR_PROTOCOL}};
    for (const auto &protocol : protocols) {
        ProtocolParams params;
        ASSERT_EQ(MapPrivacyProtocol(protocol, params), PRIVACY_PROTOCOL_SUCCESS);
        const bool pir = protocol.protocolType == ProtocolType::PIR_PROTOCOL;
        const size_t capacity = params.dataNumPerPlaintext / (pir ? kPirGroupsPerItem : kIntersectionGroupsPerItem);
        const Element element{Bytes(kDefaultCompareBits / kBitsPerByte, TARGET_BYTE),
                              HashAlg::SHA256, Bytes{0xFF}};
        const std::vector<Element> elements(capacity + 1, element);
        Bytes target;
        ASSERT_EQ(GenPrivacyTarget({element.elemKey, element.hashAlg}, protocol, {20010001, 100}, target),
                  PRIVACY_PROTOCOL_SUCCESS);
        for (bool custom : {false, true}) {
            std::shared_ptr<const SoftHeEngine> engine;
            if (custom) {
                engine.reset(new (std::nothrow) const SoftHeEngine());
                ASSERT_NE(engine, nullptr);
            }
            SetHEEngine(engine);
            State().calls.clear();
            PrivacySearchResult output;
            ASSERT_EQ(PrivacySearch(target, elements, protocol, output), PRIVACY_PROTOCOL_SUCCESS);
            ASSERT_EQ(output.resultCipherText.size(), 2U);
            EXPECT_EQ(State().calls["Deserialize"], 2U);
            EXPECT_EQ(State().calls["SerializeQuery"], 2U);
            EXPECT_EQ(State().calls["Serialize"], 2U);
            EXPECT_EQ(State().calls["New"], 2U);
        }
    }
}

HWTEST_F(PrivacyBoundaryTest, FailedBatchNeverSerializesIntermediateResults, TestSize.Level2)
{
    const OHOS::Security::PrivacyComputation::PrivacyProtocol protocol{
        DataSetSize::SIZE_256, ProtocolType::PIR_PROTOCOL};
    const Element element{Bytes(kDefaultCompareBits / kBitsPerByte, TARGET_BYTE), HashAlg::SHA256,
                          Bytes{0xFF}};
    Bytes target;
    ASSERT_EQ(GenPrivacyTarget({element.elemKey, element.hashAlg}, protocol, {20010001, 100}, target),
              PRIVACY_PROTOCOL_SUCCESS);
    auto engine = std::shared_ptr<const SoftHeEngine>(new (std::nothrow) const SoftHeEngine());
    ASSERT_NE(engine, nullptr);
    SetHEEngine(engine);
    const std::vector<std::pair<const char *, uint32_t>> failures{
        {"Deserialize", 1}, {"Encode", 1}, {"Negate", 1}, {"Add", 1},        {"Mul", 1},
        {"Encode", 3},      {"Negate", 2}, {"Add", 2},    {"Rerandomize", 1}};
    for (const auto &[operation, occurrence] : failures) {
        State().calls.clear();
        State().failAt = operation;
        State().failOccurrence = occurrence;
        PrivacySearchResult output{{Bytes{0x99}},
                                   std::vector<Bytes>{{0x88}}};
        EXPECT_EQ(PrivacySearch(target, {element}, protocol, output), PRIVACY_PROTOCOL_HE_ERROR);
        EXPECT_EQ(State().calls["SerializeQuery"], 0U) << operation;
        EXPECT_EQ(State().calls["Serialize"], 0U) << operation;
        EXPECT_EQ(output.resultCipherText, (std::vector<Bytes>{{0x99}}));
        ASSERT_TRUE(output.valueCipherText.has_value());
        EXPECT_EQ(*output.valueCipherText, (std::vector<Bytes>{{0x88}}));
    }
}

HWTEST_F(PrivacyBoundaryTest, FinalExportFailurePreservesOutput, TestSize.Level2)
{
    const OHOS::Security::PrivacyComputation::PrivacyProtocol protocol{
        DataSetSize::SIZE_256, ProtocolType::PIR_PROTOCOL};
    const Element element{Bytes(kDefaultCompareBits / kBitsPerByte, TARGET_BYTE), HashAlg::SHA256,
                          Bytes{0xFF}};
    Bytes target;
    ASSERT_EQ(GenPrivacyTarget({element.elemKey, element.hashAlg}, protocol, {20010001, 100}, target),
              PRIVACY_PROTOCOL_SUCCESS);
    for (const auto operation : {"SerializeQuery", "Serialize"}) {
        State().calls.clear();
        State().failAt = operation;
        PrivacySearchResult output{{Bytes{0x99}}, std::nullopt};
        EXPECT_EQ(PrivacySearch(target, {element}, protocol, output), PRIVACY_PROTOCOL_HE_ERROR);
        EXPECT_EQ(output.resultCipherText, (std::vector<Bytes>{{0x99}}));
        EXPECT_FALSE(output.valueCipherText.has_value());
        EXPECT_EQ(State().calls["Deserialize"], 1U);
        EXPECT_EQ(State().calls["Add"], 2U);
        EXPECT_EQ(State().calls["Mul"], 1U);
        EXPECT_EQ(State().calls["Rerandomize"], 1U);
        EXPECT_EQ(State().calls["SerializeQuery"], 1U);
    }
}
} // namespace
