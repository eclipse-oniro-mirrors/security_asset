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
//! This library exports a C ABI function for BMS to dlopen and call when an
//! installed app's APPID changes. The function forwards the request to the
//! Asset SA via IPC; the SA must be running (or will be started on demand).

#![allow(non_camel_case_types)]

use std::ffi::{CStr, c_char};
use ipc::parcel::MsgParcel;
use ipc::remote::RemoteObj;
use samgr::manage::SystemAbilityManager;
use asset_definition::ErrCode;

/// IPC code for the APPID update command (must match IpcCode::UpdateAppId).
const IPC_CODE_UPDATE_APP_ID: u32 = 11;
/// Interface token (must match SA_NAME in the Asset SA stub).
const SA_DESCRIPTOR: &str = "security_asset_service";
/// The Asset SA id (must match SA_ID in asset_ipc).
const SA_ID: i32 = 8100;
/// Fallback timeout (seconds) for loading the Asset SA, same default as the SDK.
const LOAD_TIMEOUT_IN_SECONDS: i32 = 4;
/// Success code of the SA reply protocol (must match IPC_SUCCESS in asset_ipc).
const IPC_SUCCESS: u32 = 0;

/// The candidate old APPID list passed by BMS. A null list pointer or a zero
/// count means an empty list.
#[repr(C)]
pub struct AssetOldAppIdList {
    /// Candidate old APPIDs; a null pointer means an empty list.
    pub old_appid_list: *const *const c_char,
    /// Number of candidates in the list.
    pub old_appid_count: u32,
}

/// Update the APPID of an installed app: migrate all asset data from the old
/// APPID to the new APPID. Called by BMS via dlopen. The caller cannot tell
/// which historical APPID owns the data, so it passes a candidate list; every
/// candidate is tried and a candidate without data is a no-op.
///
/// # Safety
/// All string pointers must be valid null-terminated C strings; the
/// `old_appids` pointer and its list field must be valid when non-null, and
/// the list must contain `old_appid_count` elements.
#[allow(clippy::not_unsafe_ptr_arg_deref)]
#[no_mangle]
pub extern "C" fn AssetUpdateAppId(
    new_appid: *const c_char,
    old_appids: *const AssetOldAppIdList,
    user_id: i32,
    bundle_name: *const c_char,
    app_index: i32,
) -> i32 {
    if new_appid.is_null() || bundle_name.is_null() {
        return ErrCode::InvalidArgument as i32;
    }
    let new_appid = unsafe { CStr::from_ptr(new_appid) }.to_string_lossy().to_string();
    let bundle_name = unsafe { CStr::from_ptr(bundle_name) }.to_string_lossy().to_string();
    let mut old_appid_vec: Vec<String> = Vec::new();
    if !old_appids.is_null() {
        let candidates = unsafe { &*old_appids };
        if !candidates.old_appid_list.is_null() {
            for i in 0..candidates.old_appid_count as usize {
                let appid = unsafe { *candidates.old_appid_list.add(i) };
                if appid.is_null() {
                    return ErrCode::InvalidArgument as i32;
                }
                old_appid_vec.push(unsafe { CStr::from_ptr(appid) }.to_string_lossy().to_string());
            }
        }
    }

    match send_ipc_request(&new_appid, &old_appid_vec, user_id, &bundle_name, app_index) {
        Ok(()) => 0,
        Err(code) => code,
    }
}

fn send_ipc_request(
    new_appid: &str,
    old_appid_list: &[String],
    user_id: i32,
    bundle_name: &str,
    app_index: i32,
) -> Result<(), i32> {
    // Load (and start on demand) the Asset SA from samgr.
    let proxy = load_asset_service()?;
    let mut data = MsgParcel::new();

    // Write the interface token and parameters in the same order the SA
    // stub reads them (see process_update_app_id in stub.rs).
    data.write_interface_token(SA_DESCRIPTOR).map_err(|_| ErrCode::IpcError as i32)?;
    data.write::<String>(&new_appid.to_string()).map_err(|_| ErrCode::IpcError as i32)?;
    data.write::<u32>(&(old_appid_list.len() as u32)).map_err(|_| ErrCode::IpcError as i32)?;
    for old_appid in old_appid_list {
        data.write::<String>(&old_appid.to_string()).map_err(|_| ErrCode::IpcError as i32)?;
    }
    data.write::<i32>(&user_id).map_err(|_| ErrCode::IpcError as i32)?;
    data.write::<String>(&bundle_name.to_string()).map_err(|_| ErrCode::IpcError as i32)?;
    data.write::<i32>(&app_index).map_err(|_| ErrCode::IpcError as i32)?;

    // The SA replies with a u32 code (0 = success); on failure the code is
    // the Asset ErrCode (positive) and is propagated to the caller.
    let mut reply = proxy.send_request(IPC_CODE_UPDATE_APP_ID, &mut data).map_err(|_| ErrCode::IpcError as i32)?;
    match reply.read::<u32>() {
        Ok(IPC_SUCCESS) => Ok(()),
        Ok(code) => Err(code as i32),
        Err(_) => Err(ErrCode::IpcError as i32),
    }
}

fn load_asset_service() -> Result<RemoteObj, i32> {
    // Same pattern as asset_sdk::full::Manager: load_system_ability
    // starts the SA on demand when it is not running yet.
    match SystemAbilityManager::load_system_ability(SA_ID, LOAD_TIMEOUT_IN_SECONDS) {
        Some(remote) => Ok(remote),
        None => Err(ErrCode::ServiceUnavailable as i32),
    }
}
