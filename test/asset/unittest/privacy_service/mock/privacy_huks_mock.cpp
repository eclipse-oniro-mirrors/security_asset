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

// The service objects resolve the HUKS key APIs to these definitions, so the
// root key policy and the CE derivation path are scriptable on any device.
// Parameter-set helpers still delegate to the HUKS SDK through huks_param_mock.

#include "hks_api.h"
#include "hks_error_code.h"
#include "hks_param.h"
#include "privacy_test_state.h"
#include "securec.h"

#include <algorithm>

using PrivacyServiceMock::Huks;

extern "C" int32_t HksKeyExist(const HksBlob *alias, const HksParamSet *params)
{
    (void)alias;
    (void)params;
    ++Huks().exists;
    return Huks().existResult;
}

extern "C" int32_t HksGenerateKey(const HksBlob *alias, const HksParamSet *params, HksParamSet *output)
{
    (void)alias;
    (void)params;
    (void)output;
    ++Huks().generates;
    return Huks().generateResult;
}

extern "C" int32_t HksInit(const HksBlob *alias, const HksParamSet *params, HksBlob *handle, HksBlob *token)
{
    (void)alias;
    (void)params;
    (void)token;
    ++Huks().inits;
    if (handle != nullptr && handle->data != nullptr) {
        if (memset_s(handle->data, handle->size, 1, handle->size) != EOK) {
            return HKS_ERROR_INVALID_ARGUMENT;
        }
    }
    return Huks().initResult;
}

extern "C" int32_t HksUpdate(const HksBlob *handle, const HksParamSet *params, const HksBlob *inData, HksBlob *outData)
{
    (void)handle;
    (void)params;
    (void)inData;
    if (outData != nullptr) {
        outData->size = 0;
    }
    return Huks().updateResult;
}

extern "C" int32_t HksFinish(const HksBlob *handle, const HksParamSet *params, const HksBlob *inData, HksBlob *outData)
{
    (void)handle;
    (void)params;
    ++Huks().finishes;
    if (inData == nullptr || inData->data == nullptr || outData == nullptr || outData->data == nullptr) {
        return HKS_ERROR_INVALID_ARGUMENT;
    }
    const auto copySize = std::min<size_t>(outData->size, inData->size);
    if (copySize != 0 && memcpy_s(outData->data, outData->size, inData->data, copySize) != EOK) {
        return HKS_ERROR_INVALID_ARGUMENT;
    }
    outData->size = Huks().seedBytes;
    return Huks().finishResult;
}

extern "C" int32_t HksAbort(const HksBlob *handle, const HksParamSet *params)
{
    (void)handle;
    (void)params;
    return HKS_SUCCESS;
}