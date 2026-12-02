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

//! This module implements the capability of checking whether the data owner info matches
//! one of the old app ids of the calling bundle, with the comparison done in the c++ side.

use asset_log::loge;

use crate::{ConstAssetBlob, SUCCESS};

extern "C" {
    fn IsDataOwnerInOldAppIds(uid: u64, user_id: i32, data_owner: *const ConstAssetBlob,
        matched: *mut bool) -> i32;
}

/// Check whether the app id of the data owner info matches one of the old app ids of the
/// calling bundle. Returns None if the bms query failed.
pub fn is_owner_in_old_app_ids(uid: u64, user_id: i32, owner: &[u8]) -> Option<bool> {
    let owner_blob = ConstAssetBlob { size: owner.len() as u32, data: owner.as_ptr() };
    let mut matched = false;
    match unsafe { IsDataOwnerInOldAppIds(uid, user_id, &owner_blob, &mut matched) } {
        SUCCESS => Some(matched),
        error => {
            loge!("[FATAL]Check the data owner in old app ids failed, res is {}.", error);
            None
        },
    }
}
