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

#ifndef PRIVACY_PROTOCOL_SENSITIVE_DATA_GUARD_H
#define PRIVACY_PROTOCOL_SENSITIVE_DATA_GUARD_H

#include "internal_types.h"
#include "privacy_protocol_types.h"
#include <openssl/crypto.h>
#include <optional>

namespace OHOS::Security::PrivacyComputation::internal {

inline void ClearSensitiveData(Bytes &bytes) noexcept
{
    if (!bytes.empty()) {
        OPENSSL_cleanse(bytes.data(), bytes.size());
    }
}

inline void ClearSensitiveData(Slots &slots) noexcept
{
    if (!slots.empty()) {
        OPENSSL_cleanse(slots.data(), slots.size() * sizeof(uint64_t));
    }
}

inline void ClearSensitiveData(std::vector<Bytes> &buffers) noexcept
{
    for (auto &buffer : buffers) {
        ClearSensitiveData(buffer);
    }
}

inline void ClearSensitiveData(std::vector<Slots> &buffers) noexcept
{
    for (auto &buffer : buffers) {
        ClearSensitiveData(buffer);
    }
}

template<typename T>
void ClearSensitiveData(std::optional<T> &value) noexcept
{
    if (value.has_value()) {
        ClearSensitiveData(*value);
    }
}

// Borrows a local container and wipes its remaining contents before the container is destroyed.
// Declare after the container. Transfer successful output by swap so the guard wipes the replaced contents.
template<typename T>
class SensitiveDataGuard final {
public:
    explicit SensitiveDataGuard(T &data) noexcept : data_(data) {}

    ~SensitiveDataGuard()
    {
        ClearSensitiveData(data_);
    }

    SensitiveDataGuard(const SensitiveDataGuard &) = delete;
    SensitiveDataGuard &operator=(const SensitiveDataGuard &) = delete;
    SensitiveDataGuard(SensitiveDataGuard &&) = delete;
    SensitiveDataGuard &operator=(SensitiveDataGuard &&) = delete;

private:
    T &data_;
};

} // namespace OHOS::Security::PrivacyComputation::internal

#endif // PRIVACY_PROTOCOL_SENSITIVE_DATA_GUARD_H
