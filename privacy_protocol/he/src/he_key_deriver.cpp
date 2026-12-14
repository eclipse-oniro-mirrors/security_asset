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

#include "he_key_deriver.h"
#include "privacy_error_code.h"
#include "privacy_log.h"
#include <array>
#include <mutex>
#include <openssl/crypto.h>
#include <openssl/evp.h>
#include <utility>

namespace OHOS::Security::PrivacyComputation::internal {
namespace {
std::mutex g_seedMutex;
std::shared_ptr<const IHeSeedDeriver> g_seedDeriver;
} // namespace

void SetHeSeedDeriver(std::shared_ptr<const IHeSeedDeriver> deriver) noexcept
{
    std::lock_guard<std::mutex> lock(g_seedMutex);
    g_seedDeriver = std::move(deriver);
}

HeSeed::~HeSeed()
{
    OPENSSL_cleanse(bytes.data(), bytes.size());
}

int32_t HeKeyDeriver::DeriveKey(const CallerIdentity &identity, HeSeed &seed) const noexcept
{
    LOGI("seed identity derivation begin");
    std::array<uint8_t, kIdentityHashSize> digest{};
    uint32_t digestSize = 0;
    const auto digestRet =
        EVP_Digest(identity.keyMaterial.data(), identity.keyMaterial.size(), digest.data(), &digestSize,
                   EVP_sha256(), nullptr);
    if (digestRet != 1 || digestSize != digest.size()) {
        OPENSSL_cleanse(digest.data(), digest.size());
        LOGE("seed identity digest failed");
        return PRIVACY_PROTOCOL_CRYPTO_ERROR;
    }
    std::shared_ptr<const IHeSeedDeriver> deriver;
    {
        std::lock_guard<std::mutex> lock(g_seedMutex);
        deriver = g_seedDeriver;
    }
    const auto ret =
        deriver ? deriver->Derive(identity, digest, seed) : PRIVACY_PROTOCOL_HE_ERROR;
    OPENSSL_cleanse(digest.data(), digest.size());
    if (ret != PRIVACY_PROTOCOL_SUCCESS) {
        LOGE("seed derivation failed, providerPresent=%{public}d, ret=%{public}d", deriver ? 1 : 0, ret);
    } else {
        LOGI("seed derivation success, seedBytes=%{public}zu", seed.bytes.size());
    }
    return ret;
}
} // namespace OHOS::Security::PrivacyComputation::internal
