/*
 * Copyright (c) 2023-2024 Huawei Device Co., Ltd.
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

//! This module implements the stub of the Asset service.

use asset_common::{AutoCounter, CallingInfo, Counter, OwnerType, ProcessInfo, ProcessInfoDetail};
use asset_db_operator::database_file_upgrade::construct_splited_db_name;
use ipc::{parcel::MsgParcel, remote::RemoteStub, IpcResult, IpcStatusCode};

use asset_ipc::{
    deserialize_map, deserialize_maps, serialize_batch_result, serialize_maps,
    serialize_sync_result, IpcCode, IPC_SUCCESS, SA_NAME,
};
 use asset_sdk::{ 
    macros_lib,
    AssetError, ErrCode, Result, Tag, Value, 
 };
use asset_log::{loge, logi};
use asset_plugin::asset_plugin::AssetPlugin;
use asset_plugin_interface::plugin_interface::{
    EventType, ExtDbMap, PARAM_NAME_APP_INDEX, PARAM_NAME_BUNDLE_NAME, PARAM_NAME_IS_HAP, PARAM_NAME_USER_ID,
};

use crate::{upgrade_operator::upgrade_single_clone_app_data, AssetService};

const REDIRECT_START_CODE: u32 = 200;

const HAP_OWNER_TYPES: [OwnerType; 2] = [OwnerType::Hap, OwnerType::HapGroup];

impl RemoteStub for AssetService {
    fn on_remote_request(
        &self,
        code: u32,
        data: &mut ipc::parcel::MsgParcel,
        reply: &mut ipc::parcel::MsgParcel,
    ) -> i32 {
        let counter = Counter::get_instance();
        if counter.lock().unwrap().is_stop() {
            loge!("[FATAL]Service is stop.");
            let _ = reply_handle(
                Err(AssetError { 
                    code: ErrCode::ServiceUnavailable, 
                    msg: "service stop".to_string(),
                    call_chain: AssetError::shorten_func_name(macros_lib::hisysevent::function!()).to_string(),
                }),
                reply,
            );
            return IPC_SUCCESS as i32;
        }
        let _counter_user = AutoCounter::new();
        if !self.system_ability.cancel_idle() {
            loge!("[FATAL]Cancel idle failed. Service is stop.");
            let _ = reply_handle(
                Err(AssetError { 
                    code: ErrCode::ServiceUnavailable, 
                    msg: "service stop".to_string(),
                    call_chain: AssetError::shorten_func_name(macros_lib::hisysevent::function!()).to_string(),
                }),
                reply,
            );
            return IPC_SUCCESS as i32;
        }

        if code >= REDIRECT_START_CODE {
            return on_extension_request(self, code, data, reply);
        }

        match on_remote_request(self, code, data, reply) {
            Ok(_) => IPC_SUCCESS as i32,
            Err(e) => e as i32,
        }
    }

    fn descriptor(&self) -> &'static str {
        SA_NAME
    }
}

fn on_app_request(code: IpcCode, process_info: &ProcessInfo, calling_info: &CallingInfo) -> Result<()> {
    if code as u32 > IpcCode::PostQuery as u32 {
        // No need to process upgrade event.
        return Ok(());
    }

    let app_index = match &process_info.process_info_detail {
        ProcessInfoDetail::Hap(hap_info) => hap_info.app_index,
        ProcessInfoDetail::Native(_) => 0,
    };
    let mut params = ExtDbMap::new();

    // to get the real user id to operate Asset
    params.insert(PARAM_NAME_USER_ID, Value::Number(calling_info.user_id() as u32));
    params.insert(PARAM_NAME_BUNDLE_NAME, Value::Bytes(process_info.process_name.clone()));
    params.insert(PARAM_NAME_IS_HAP, Value::Bool(HAP_OWNER_TYPES.contains(&process_info.owner_type)));
    params.insert(PARAM_NAME_APP_INDEX, Value::Number(app_index as u32));

    if let Ok(load) = AssetPlugin::get_instance().load_plugin() {
        match load.process_event(EventType::OnAppCall, &mut params) {
            Ok(()) => return Ok(()),
            Err(code) => {
                return macros_lib::log_throw_error!(macros_lib::hisysevent::function!(),
                    ErrCode::BmsError, "[FATAL]process on app call event failed, code: {}", code)
            },
        }
    }
    Ok(())
}

fn process_batch_data(
    stub: &AssetService,
    data: &mut MsgParcel,
    reply: &mut MsgParcel,
    ipc_code: &IpcCode
) -> IpcResult<()> {
    let attributes_array = deserialize_maps(data).map_err(asset_err_handle)?;
    if attributes_array.is_empty() {
        match ipc_code {
            IpcCode::BatchUpdate | IpcCode::BatchAdd => return reply_handle(
                macros_lib::log_throw_error!(macros_lib::hisysevent::function!(),
                    ErrCode::InvalidArgument, "[FATAL]The array is empty."), reply),
            _ => {return reply_handle(Ok(()), reply);}
        }
    }
    let map = &attributes_array[0];
    let process_info = ProcessInfo::build(map.get(&Tag::GroupId), None, false).map_err(asset_err_handle)?;
    let calling_info = CallingInfo::build(map.get(&Tag::UserId).cloned(), &process_info);
    match ipc_code {
        IpcCode::BatchAdd => {
            match stub.batch_add(&calling_info, &attributes_array) {
                Ok(res) => {
                    reply_handle(Ok(()), reply)?;
                    serialize_batch_result(&res, reply).map_err(asset_err_handle)
                },
                Err(e) => reply_handle(Err(e), reply),
            }
        },
        IpcCode::BatchRemove => {
            reply_handle(stub.batch_remove(&calling_info, &attributes_array), reply)
        },
        IpcCode::BatchUpdate => {
            let attributes_to_update_array = deserialize_maps(data).map_err(asset_err_handle)?;
            match stub.batch_update(&calling_info, &attributes_array, &attributes_to_update_array) {
                Ok(res) => {
                    reply_handle(Ok(()), reply)?;
                    serialize_batch_result(&res, reply).map_err(asset_err_handle)
                },
                Err(e) => reply_handle(Err(e), reply),
            }
        },
        _ => {reply_handle(Ok(()), reply)}
    }
}

fn on_remote_request(stub: &AssetService, code: u32, data: &mut MsgParcel, reply: &mut MsgParcel) -> IpcResult<()> {
    match data.read_interface_token() {
        Ok(interface_token) if interface_token == stub.descriptor() => {},
        _ => {
            loge!("[FATAL][SA]Invalid interface token.");
            return Err(IpcStatusCode::Failed);
        },
    }
    let ipc_code = IpcCode::try_from(code).map_err(asset_err_handle)?;
    // Forward privacy computation IPC codes to the privacy dispatcher.
    if matches!(ipc_code, IpcCode::PrivacyGenTarget | IpcCode::PrivacyDecryptCiphertext) {
        return crate::privacy::request(code, data, reply);
    }
    // Handle the BMS APPID update before the normal flow (raw parcel, not AssetMap).
    if matches!(ipc_code, IpcCode::UpdateAppId) {
        return process_update_app_id(data, reply);
    }
    match ipc_code {
        IpcCode::BatchAdd | IpcCode::BatchRemove | IpcCode::BatchUpdate => {
            return process_batch_data(stub, data, reply, &ipc_code);
        },
        _ => {}
    }

    let map = deserialize_map(data).map_err(asset_err_handle)?;
    let process_info = ProcessInfo::build(map.get(&Tag::GroupId), None, false).map_err(asset_err_handle)?;
    let calling_info = CallingInfo::build(map.get(&Tag::UserId).cloned(), &process_info);
    on_app_request(ipc_code, &process_info, &calling_info).map_err(asset_err_handle)?;

    let hap_info = construct_splited_db_name(&calling_info, false).map_err(asset_err_handle)?;
    let _ = upgrade_single_clone_app_data(calling_info.user_id(), hap_info).map_err(asset_err_handle);

    match ipc_code {
        IpcCode::Add => reply_handle(stub.add(&calling_info, &map), reply),
        IpcCode::Remove => reply_handle(stub.remove(&calling_info, &map), reply),
        IpcCode::Update => {
            let update_map = deserialize_map(data).map_err(asset_err_handle)?;
            reply_handle(stub.update(&calling_info, &map, &update_map), reply)
        },
        IpcCode::PreQuery => match stub.pre_query(&calling_info, &map) {
            Ok(res) => {
                reply_handle(Ok(()), reply)?;
                reply.write::<Vec<u8>>(&res)
            },
            Err(e) => reply_handle(Err(e), reply),
        },
        IpcCode::Query => match stub.query(&calling_info, &map) {
            Ok(res) => {
                reply_handle(Ok(()), reply)?;
                serialize_maps(&res, reply).map_err(asset_err_handle)
            },
            Err(e) => reply_handle(Err(e), reply),
        },
        IpcCode::PostQuery => reply_handle(stub.post_query(&calling_info, &map), reply),
        IpcCode::QuerySyncResult => match stub.query_sync_result(&calling_info, &map) {
            Ok(res) => {
                reply_handle(Ok(()), reply)?;
                serialize_sync_result(&res, reply).map_err(asset_err_handle)
            },
            Err(e) => reply_handle(Err(e), reply),
        },
        _ => {reply_handle(Ok(()), reply)}
    }
}

fn on_extension_request(_stub: &AssetService, code: u32, data: &mut MsgParcel, reply: &mut MsgParcel) -> i32 {
    if let Ok(load) = AssetPlugin::get_instance().load_plugin() {
        match load.redirect_request(code, data, reply) {
            Ok(()) => {
                logi!("process redirect request success.");
                return IPC_SUCCESS as i32;
            },
            Err(code) => {
                loge!("process redirect request failed, code: {}", code);
                return code as i32;
            },
        }
    }
    IpcStatusCode::Failed as i32
}

extern "C" {
    fn IsCallerBms() -> bool;
}

/// Upper bound of candidate old APPIDs accepted from one IPC request.
const MAX_CANDIDATE_APPIDS: u32 = 100000;
fn process_update_app_id(
    data: &mut MsgParcel,
    reply: &mut MsgParcel,
) -> IpcResult<()> {
    // Only the bundle manager service (the dlopen so is loaded inside the
    // BMS process, SA 401) may trigger the APPID migration (spec R-12).
    if !unsafe { IsCallerBms() } {
        loge!("[IPC]Asset update app id: the caller is not BMS, rejected.");
        return Err(IpcStatusCode::InvalidValue);
    }
    // Read parameters in the same order as the dl_operator writes them.
    let new_appid = data.read::<String>().map_err(ipc_err_handle)?;
    let count = data.read::<u32>().map_err(ipc_err_handle)?;
    if count > MAX_CANDIDATE_APPIDS {
        loge!("[IPC]Asset update app id: candidate count {} exceeds limit.", count);
        return Err(IpcStatusCode::InvalidValue);
    }
    let mut old_appid_list: Vec<String> = Vec::with_capacity(count as usize);
    for _ in 0..count {
        old_appid_list.push(data.read::<String>().map_err(ipc_err_handle)?);
    }
    let user_id = data.read::<i32>().map_err(ipc_err_handle)?;
    let bundle_name = data.read::<String>().map_err(ipc_err_handle)?;
    let app_index = data.read::<i32>().map_err(ipc_err_handle)?;
    // Truncate the candidate list in logs to prevent flooding (up to 100K).
    let preview: Vec<&str> = old_appid_list.iter().take(3).map(|s| s.as_str()).collect();
    logi!("Update app id: bundle={}, user={}, app_index={}, candidates:[{}...]({} total), new={}",
        bundle_name, user_id, app_index, preview.join(","), old_appid_list.len(), new_appid);
    // The migration may iterate a large amount of data (every row of the
    // bundle databases): run it in a background thread so the BMS caller
    // gets an immediate response instead of blocking on the IPC (which
    // could freeze the BMS process on slow upgrades, spec R-12).
    ylong_runtime::spawn(async move {
        // Hold an auto counter for the whole migration: without it the SA
        // could go idle and be unloaded while the async migration is still
        // running (the IPC reply has already been sent).
        let _counter = AutoCounter::new();
        let new_owner = format!("{}_{}", new_appid, app_index);
        let start_time = std::time::Instant::now();
        let result = crate::operations::old_appid_upgrade::upgrade_user_dbs(
            user_id,
            &bundle_name,
            app_index,
            new_owner.as_bytes(),
            Some(&old_appid_list),
        );
        match &result {
            Ok(()) => logi!("Update app id async: migration done, bundle={}.", bundle_name),
            Err(e) => loge!(
                "[FATAL]Update app id async: migration failed, bundle={}, code:{}, msg:{}",
                bundle_name, e.code as u32, e.msg),
        };
        let new_calling = asset_common::CallingInfo::new(
            user_id,
            asset_common::OwnerType::Hap,
            new_owner.as_bytes().to_vec(),
            None,
        );
        crate::sys_event::report_op_result(
            &new_calling,
            start_time,
            "update_app_id",
            &format!("bundle:{}, candidates_count:{}, new:{}", bundle_name, old_appid_list.len(), new_appid),
            &result,
        );
    });
    // Reply immediately: the migration is accepted and runs asynchronously.
    reply.write::<u32>(&IPC_SUCCESS)?;
    Ok(())
}

fn asset_err_handle(e: AssetError) -> IpcStatusCode {
    loge!("[IPC]Asset error code = {}, msg is {}", e.code, e.msg);
    IpcStatusCode::InvalidValue
}

fn ipc_err_handle(e: IpcStatusCode) -> IpcStatusCode {
    loge!("[IPC]Asset IPC error = {:?}", e);
    IpcStatusCode::InvalidValue
}

fn reply_handle(ret: Result<()>, reply: &mut MsgParcel) -> IpcResult<()> {
    match ret {
        Ok(_) => reply.write::<u32>(&IPC_SUCCESS),
        Err(e) => {
            reply.write::<u32>(&(e.code as u32))?;
            reply.write::<String>(&e.msg)
        },
    }
}
