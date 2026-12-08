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

//! This module implements the batch old app id matching: the distinct app
//! ids of the legacy rows are sent to the c++ side in one call, which queries
//! the bms GetBundleInfoV9 once and writes one match byte per app id.

use asset_log::loge;

use crate::{ConstAssetBlob, MutAssetBlob, SUCCESS};

/// The max length of the app id buffer passed to the c++ side.
const MAX_APP_ID_LEN: usize = 1024;

extern "C" {
    fn MatchOldAppIds(bundleName: *const u8, userId: i32,
        appIds: *const ConstAssetBlob, matches: *mut MutAssetBlob) -> i32;
    fn GetBundleAppId(bundleName: *const u8, userId: i32, appId: *mut MutAssetBlob) -> i32;
}

/// Check a batch of app ids against the old app ids of the bundle with one
/// bms call: the app ids are joined by '\n' and passed to the c++ side,
/// which queries GetBundleInfoV9 once and writes one match byte per app id.
/// Returns a Vec<bool> of the same length as app_ids, or None if failed.
pub fn match_old_app_ids(bundle_name: &str, user_id: i32, app_ids: &[String]) -> Option<Vec<bool>> {
    if app_ids.is_empty() {
        return Some(Vec::new());
    }
    let mut bundle_name_c = bundle_name.as_bytes().to_vec();
    bundle_name_c.push(b'\0');
    let input = app_ids.join("\n");
    let input_blob = ConstAssetBlob { size: input.len() as u32, data: input.as_ptr() };
    let mut flags = vec![0u8; app_ids.len()];
    let mut flags_blob = MutAssetBlob { size: flags.len() as u32, data: flags.as_mut_ptr() };
    let res = unsafe { MatchOldAppIds(bundle_name_c.as_ptr(), user_id, &input_blob, &mut flags_blob) };
    if res == SUCCESS {
        Some(flags.iter().map(|&flag| flag != 0).collect())
    } else {
        loge!("[FATAL]Match the old app ids failed, res is {}.", res);
        None
    }
}

/// Query the current app id of the given bundle from the bms. The event only
/// carries the bundle name and the app index; the current app id is always
/// fetched from the bundle manager at the upgrade time. Returns None if the
/// bms query failed.
pub fn get_bundle_app_id(bundle_name: &str, user_id: i32) -> Option<String> {
    let mut bundle_name_c = bundle_name.as_bytes().to_vec();
    bundle_name_c.push(b'\0');
    let mut app_id = vec![0u8; MAX_APP_ID_LEN];
    let mut app_id_blob = MutAssetBlob { size: app_id.len() as u32, data: app_id.as_mut_ptr() };
    let res = unsafe { GetBundleAppId(bundle_name_c.as_ptr(), user_id, &mut app_id_blob) };
    if res == SUCCESS {
        app_id.truncate(app_id_blob.size as usize);
        Some(String::from_utf8_lossy(&app_id).to_string())
    } else {
        loge!("[FATAL]Get the bundle app id failed, res is {}.", res);
        None
    }
}
