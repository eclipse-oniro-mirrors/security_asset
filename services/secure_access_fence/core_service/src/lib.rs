/*
 * Copyright (c) 2023-2025 Huawei Device Co., Ltd.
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

//! This module implements secure access fence service.

use ipc::parcel::MsgParcel;
use samgr::manage::SystemAbilityManager;
use std::ffi::{c_char, CString};
use std::os::raw::c_char as raw_c_char;
use std::time::Duration;
use std::time::Instant;
use system_ability_fwk::{
    ability::{Ability, Handler},
    cxx_share::SystemAbilityOnDemandReason,
};
use ylong_runtime::builder::RuntimeBuilder;

use saf_common::{AutoCounter, Counter, TaskManager};
use saf_definition::{macros_lib, ErrCode, Result, CliInfo, VerifyTicketInfo,
    PermissionQuery, RemoteAuthPackage, RemoteUserAuthResults, RemoteInfo, TaskIdentity, TaskIdentityInfo};
use saf_ipc::SA_ID;
use saf_log::{logd, loge, logi};
use saf_plugin::saf_plugin::{SAFContext, SAFPlugin};

use saf_utils::get_compact_json_value;

use crate::wrapper::{cxx_is_screen_locked, is_callback_registry_empty, notify_error, notify_performance_metrics};
use crate::remote_control::{BatchGenerateResult, BatchVerifyResult};
use crate::critical_manager::CriticalManager;

mod common_event;
mod critical_manager;
mod remote_control;
mod remote_grant_status;
mod stub;
mod task_identity;
mod ticket_operation;
mod wrapper;

#[macro_use]
mod metrics_macro;

const GET_TICKET_INFO_PERMISSION: &str = "ohos.permission.GET_TICKET_INFO";
const QUERY_TOOL_PERMISSIONS: &str = "ohos.permission.QUERY_TOOL_PERMISSIONS";
const INTERACT_ACROSS_LOCAL_ACCOUNTS: &str = "ohos.permission.INTERACT_ACROSS_LOCAL_ACCOUNTS";

const JSON_KEY_MESSAGE: &str = "message";
const JSON_KEY_CHALLENGE: &str = "challenge";
const JSON_KEY_TICKET: &str = "ticket";
const JSON_KEY_CALLER_TOKEN_ID: &str = "callerTokenId";
const JSON_KEY_CALLER_UID: &str = "callerUid";
const JSON_KEY_CLI_INFOS: &str = "cliInfos";
const JSON_KEY_CLI_CMD_NAME: &str = "cliCmdName";
const JSON_KEY_SUB_CLI_CMD_NAME: &str = "subCliCmdName";
const JSON_KEY_PERMISSION_LIST: &str = "permissionList";
const JSON_KEY_START_TIME: &str = "startTime";
const JSON_KEY_TICKET_EXPIRE_TIME_MS: &str = "ticketExpireTimeMs";
const JSON_KEY_NEED_UNLOCK_SCREEN: &str = "needUnlockScreen";
const METRIC_ITEM_COUNT_TICKET_VERIFY: i32 = 1;
const DEFAULT_DOMAIN_ID: &str = "";
const STRING_QUOTE: char = '"';
const EXEC_PUBLIC_CLI_TOOL_PERMISSION: &str = "ohos.permission.EXEC_PUBLIC_CLI_TOOL";
const AUTH_STATUS_AUTHORIZED: i32 = 2;
const MAX_CLI_CMD_INFOS_COUNT: usize = 300;
const MAX_CMD_NAME_LENGTH: usize = 512;
const MAX_TICKET_EXPIRE_TIME_MS: i32 = 60_000;
extern "C" {
    fn CheckPermission(permission: *const raw_c_char) -> bool;
    fn CheckIsSystemHap() -> bool;
    fn CheckIsSystemSa() -> bool;
}

struct SAFAbility;

#[repr(C)]
struct StringArray {
    size: u32,
    data: *const *const c_char,
}

#[repr(C)]
struct CommonEventInfoFfi {
    event_type: *const c_char,
    want: StringArray,
}

const DELAYED_UNLOAD_TIME_IN_SEC: i32 = 60; // 60s
const UNLOAD_CHECK_INTERVAL_IN_SEC: u64 = 3;
const SEC_TO_MILLISEC: i32 = 1000;
// Estimated time for async task identity disk cleanup for one os account.
const DISK_CLEANUP_TIME_IN_MS: i32 = 1500;

pub(crate) fn unload_sa() {
    let start_time = Instant::now();
    ylong_runtime::spawn(async move {
        loop {
            ylong_runtime::time::sleep(Duration::from_secs(UNLOAD_CHECK_INTERVAL_IN_SEC)).await;
            let counter = Counter::get_instance();
            if counter.lock().unwrap().count() > 0 {
                continue;
            }

            if let Ok(load) = SAFPlugin::get_instance().load_plugin() {
                if load.get_working_request_num() > 0 {
                    continue;
                }
            }

            let task_manager = TaskManager::get_instance();
            if !task_manager.lock().unwrap().is_empty() {
                continue;
            }

            if ticket_operation::challenge_store::global_challenge_store().max_remaining_time_ms() > 0 {
                continue;
            }

            if !is_callback_registry_empty() {
                continue;
            }

            CriticalManager::get_instance().set_critical(false);
            if start_time.elapsed() >= Duration::from_secs(DELAYED_UNLOAD_TIME_IN_SEC as u64) {
                SystemAbilityManager::unload_system_ability(SA_ID);
                break;
            }
        }
    });
}

impl Ability for SAFAbility {
    fn on_start_with_reason(&self, reason: SystemAbilityOnDemandReason, handler: Handler) {
        logi!("Start SAF SA service, reason_id: {:?}", reason.reason_id);
        if let Err(e) = RuntimeBuilder::new_multi_thread().worker_num(1).max_blocking_pool_size(1).build_global() {
            loge!("[WARNING]Ylong new global thread failed! {}", e);
        };
        let _ = start_service(handler);
        common_event::handle_common_event(reason);
    }

    fn on_active(&self, reason: SystemAbilityOnDemandReason) {
        common_event::handle_common_event(reason);
    }

    fn on_system_ability_load_event(&self, said: i32, _device_id: String) {
        CriticalManager::get_instance().on_system_ability_load(said);
    }

    fn on_system_ability_remove_event(&self, said: i32, _device_id: String) {
        CriticalManager::get_instance().on_system_ability_remove(said);
    }

    fn on_idle(&self, reason: SystemAbilityOnDemandReason) -> i32 {
        let counter = Counter::get_instance();
        if counter.lock().unwrap().count() > 0 {
            logi!(
                "SAF service on idle not success for use_account: {}, delay time: {}s",
                counter.lock().unwrap().count(),
                UNLOAD_CHECK_INTERVAL_IN_SEC
            );
            return UNLOAD_CHECK_INTERVAL_IN_SEC as i32 * SEC_TO_MILLISEC;
        }

        let remaining_ms = ticket_operation::challenge_store::global_challenge_store().max_remaining_time_ms();
        if remaining_ms > 0 {
            logi!(
                "SAF service on idle not success for pending challenges, delay time: {}ms",
                remaining_ms
            );
            return remaining_ms.min(ticket_operation::challenge_store::MAX_CHALLENGE_VALIDITY_MS) as i32;
        }

        let delay_time = match SAFPlugin::get_instance().load_plugin() {
            Ok(loader) => {
                let delay_time = loader.on_idle();
                if delay_time == 0 {
                    logd!("Saf service idle, reason: {}", reason.name);
                    0
                } else {
                    UNLOAD_CHECK_INTERVAL_IN_SEC as i32 * SEC_TO_MILLISEC
                }
            },
            Err(_) => {
                loge!("load plugin failed.");
                0
            },
        };

        // If there are registered GUI callbacks, the SA must stay alive so the
        // caller process can be reached via IPC callback. Delay unload by the
        // standard check interval.
        if !is_callback_registry_empty() {
            logi!("SAF service on idle: GUI callback registry non-empty, delaying unload");
            return UNLOAD_CHECK_INTERVAL_IN_SEC as i32 * SEC_TO_MILLISEC;
        }

        // If async disk cleanup was scheduled, ensure the SA stays alive until cleanup finishes.
        let store = task_identity::store::global_task_identity_store();
        let os_account_num = store.on_idle_cleanup();
        let clean_time = os_account_num as i32 * DISK_CLEANUP_TIME_IN_MS;
        if delay_time < clean_time {
            logi!("disk cleanup scheduled, delay unload by {}ms", clean_time);
            return clean_time;
        }

        if delay_time == 0 {
            CriticalManager::get_instance().set_critical(false);
        }
        delay_time
    }

    fn on_stop(&self) {
        logi!("SAF service on_stop");
        let counter = Counter::get_instance();
        match SAFPlugin::get_instance().load_plugin() {
            Ok(loader) => {
                loader.on_stop();
            },
            Err(_) => loge!("load plugin failed."),
        }
        counter.lock().unwrap().stop();
        common_event::unsubscribe();
        CriticalManager::get_instance().stop();
    }

    fn on_extension(&self, extension: String, data: &mut MsgParcel, reply: &mut MsgParcel) -> i32 {
        logi!("SAF on_extension, extension is {}", extension);
        let _counter_user = AutoCounter::new();
        if let Ok(load) = SAFPlugin::get_instance().load_plugin() {
            match load.on_sa_extension(extension, data, reply) {
                Ok(()) => logi!("process sa extension event success."),
                Err(code) => loge!("process sa extension event failed, code: {}", code),
            };
        }
        logi!("SAF on_extension end");
        0
    }
}

fn start_service(handler: Handler) -> Result<()> {
    // 加载plugin插件
    match SAFPlugin::get_instance().load_plugin() {
        Ok(loader) => {
            let _tr = loader.init(Box::new(SAFContext {}));
            loader.on_start();
            logi!("load plugin success.");
        },
        Err(_) => loge!("load plugin failed."),
    }

    if !handler.publish(SAFService::new(handler.clone())) {
        return macros_lib::log_throw_error!(ErrCode::IpcError, "SAF publish stub object failed");
    };

    common_event::subscribe();
    CriticalManager::get_instance().subscribe(&handler);
    Ok(())
}

#[used]
#[link_section = ".init_array"]
static A: extern "C" fn() = {
    extern "C" fn init() {
        let Some(sa) = SAFAbility.build_system_ability(SA_ID, true) else {
            loge!("Create SAF service failed.");
            return;
        };

        sa.register();
    }
    init
};

struct SAFService {
    system_ability: system_ability_fwk::ability::Handler,
}

impl SAFService {
    pub(crate) fn new(handler: system_ability_fwk::ability::Handler) -> Self {
        Self { system_ability: handler }
    }

    fn batch_generate_ticket(&self, os_account_id: i32, caller_id: &str, domain_id: &str, messages: &[String]) ->
        Result<Vec<VerifyTicketInfo>> {
        let permission = CString::new(GET_TICKET_INFO_PERMISSION).unwrap();
        if unsafe { !CheckPermission(permission.as_ptr()) } {
            loge!("Permission denied! Need {}", GET_TICKET_INFO_PERMISSION);

            notify_error(
                "Permission denied".to_string(),
                ErrCode::PermissionDenied as i32,
                os_account_id,
                "batch_generate_ticket".to_string(),
            );

            return macros_lib::log_throw_error!(ErrCode::PermissionDenied,
                "Permission denied! Need {}", GET_TICKET_INFO_PERMISSION);
        }

        let mut is_locked: bool = true;
        let ret = cxx_is_screen_locked(os_account_id, &mut is_locked);
        if ret != 0 || is_locked {
            loge!("check_screen_lock_status: screen locked, ret={}, is_locked={}", ret, is_locked);
            return macros_lib::log_throw_error!(ErrCode::ScreenIsLocked, "Screen is locked");
        }

        execute_with_metrics!(
            "batch_generate_ticket",
            ticket_operation::batch_generate_ticket,
            messages.len() as i32,
            os_account_id,
            caller_id,
            domain_id,
            messages
        )
    }

    fn batch_verify_ticket(
        &self, os_account_id: i32, caller_id: &str, domain_id: &str, verify_infos: &[VerifyTicketInfo]) ->
        Result<Vec<i32>> {
        let permission = CString::new(GET_TICKET_INFO_PERMISSION).unwrap();
        if unsafe { !CheckPermission(permission.as_ptr()) } {
            loge!("Permission denied! Need {}", GET_TICKET_INFO_PERMISSION);

            notify_error(
                "Permission denied".to_string(),
                ErrCode::PermissionDenied as i32,
                os_account_id,
                "batch_verify_ticket".to_string(),
            );

            return macros_lib::log_throw_error!(ErrCode::PermissionDenied,
                "Permission denied! Need {}", GET_TICKET_INFO_PERMISSION);
        }

        let mut is_locked: bool = true;
        let ret = cxx_is_screen_locked(os_account_id, &mut is_locked);
        if ret != 0 || is_locked {
            loge!("check_screen_lock_status: screen locked, ret={}, is_locked={}", ret, is_locked);
            return macros_lib::log_throw_error!(ErrCode::ScreenIsLocked, "Screen is locked");
        }

        execute_with_metrics!(
            "batch_verify_ticket",
            ticket_operation::batch_verify_ticket,
            verify_infos.len() as i32,
            os_account_id,
            caller_id,
            domain_id,
            verify_infos
        )
    }

    fn verify_ticket(&self, os_account_id: i32, caller_id: &str, verify_info_str: &str) -> Result<Vec<CliInfo>> {
        let permission = CString::new(GET_TICKET_INFO_PERMISSION).unwrap();
        if unsafe { !CheckPermission(permission.as_ptr()) } {
            loge!("Permission denied! Need {}", GET_TICKET_INFO_PERMISSION);

            notify_error(
                "Permission denied".to_string(),
                ErrCode::PermissionDenied as i32,
                os_account_id,
                "verify_ticket".to_string(),
            );

            return macros_lib::log_throw_error!(ErrCode::PermissionDenied,
                "Permission denied! Need {}", GET_TICKET_INFO_PERMISSION);
        }

        execute_with_metrics!(
            "verify_ticket",
            verify_ticket_impl,
            METRIC_ITEM_COUNT_TICKET_VERIFY,
            os_account_id,
            caller_id,
            verify_info_str
        )
    }

    fn generate_controlled_device_package(
        &self, os_account_id: i32, queries: Vec<PermissionQuery>
    ) -> BatchGenerateResult {
        if let Err(code) = check_query_tool_permission(os_account_id, "generate_controlled_device_package") {
            return BatchGenerateResult {
                packages: vec![remote_control::create_empty_package(); queries.len()],
                error_code: code as i32,
            };
        }
        execute_with_metrics_batch!(
            "generate_controlled_device_package",
            remote_control::generate_controlled_device_package,
            queries.len() as i32,
            os_account_id,
            queries
        )
    }

    fn verify_controlled_device_package(
        &self, os_account_id: i32, packages: Vec<RemoteAuthPackage>
    ) -> BatchVerifyResult {
        if let Err(code) = check_query_tool_permission(os_account_id, "verify_controlled_device_package") {
            return BatchVerifyResult {
                results: Vec::new(),
                error_code: code as i32,
            };
        }
        execute_with_metrics_batch!(
            "verify_controlled_device_package",
            remote_control::verify_controlled_device_package,
            packages.len() as i32,
            os_account_id,
            packages
        )
    }

    fn generate_controller_device_package(
        &self, os_account_id: i32, remote_user_auth_results: Vec<RemoteUserAuthResults>
    ) -> BatchGenerateResult {
        if let Err(code) = check_query_tool_permission(os_account_id, "generate_controller_device_package") {
            return BatchGenerateResult {
                packages: vec![remote_control::create_empty_package(); remote_user_auth_results.len()],
                error_code: code as i32,
            };
        }
        execute_with_metrics_batch!(
            "generate_controller_device_package",
            remote_control::generate_controller_device_package,
            remote_user_auth_results.len() as i32,
            os_account_id,
            remote_user_auth_results
        )
    }

    fn verify_controller_device_package(
        &self, os_account_id: i32, packages: Vec<RemoteAuthPackage>, remote_info: &RemoteInfo
    ) -> BatchVerifyResult {
        if let Err(code) = check_query_tool_permission(os_account_id, "verify_controller_device_package") {
            return BatchVerifyResult {
                results: Vec::new(),
                error_code: code as i32,
            };
        }
        execute_with_metrics_batch!(
            "verify_controller_device_package",
            remote_control::verify_controller_device_package,
            packages.len() as i32,
            os_account_id,
            packages,
            remote_info
        )
    }

    fn request_tool_ticket(
        &self,
        os_account_id: i32,
        cli_cmd_infos: Vec<wrapper::ffi::CxxCommandInfo>,
        ticket_expire_time_ms: i32,
    ) -> Result<wrapper::ffi::CxxTicketQueryResult> {
        let start_time = Instant::now();
        let function_name = "request_tool_ticket".to_string();
        let item_count = cli_cmd_infos.len() as i32;

        let result = do_request_tool_ticket(cli_cmd_infos, ticket_expire_time_ms);

        match &result {
            Ok(_) => {
                let elapsed_time = start_time.elapsed().as_millis() as i32;
                notify_performance_metrics(
                    item_count,
                    elapsed_time,
                    os_account_id,
                    function_name.clone(),
                );
                logi!("{} success: elapsed={}ms", function_name, elapsed_time);
            },
            Err(e) => {
                let elapsed_time = start_time.elapsed().as_millis() as i32;
                notify_error(
                    format!("{} failed: {}", function_name, e.msg),
                    e.code as i32,
                    os_account_id,
                    function_name.clone(),
                );
                loge!("{} failed: code={}, elapsed={}ms", function_name, e.code, elapsed_time);
            },
        }
        result
    }

    fn query_static_cli_cmd_permissions(
        &self,
        os_account_id: i32,
        cmds: Vec<wrapper::ffi::CxxCommandInfo>,
        caller_token_id: u32,
    ) -> Result<Vec<wrapper::ffi::CxxCommandPermissionInfo>> {
        let cmd_count = cmds.len() as i32;
        execute_with_metrics!(
            "query_static_cli_cmd_permissions",
            do_query_static_cli_cmd_permissions,
            cmd_count,
            os_account_id,
            cmds,
            caller_token_id
        )
    }

    fn generate_task_challenge(
        &self,
        os_account_id: i32,
        caller: u32,
        mut info: TaskIdentityInfo,
    ) -> Result<Vec<u8>> {
        if let Err(code) = check_query_tool_permission(os_account_id, "generate_task_challenge") {
            return macros_lib::log_throw_error!(code, "Permission denied");
        }
        // caller (uid) is resolved once by the stub and passed down.
        execute_with_metrics_single!(
            "generate_task_challenge",
            task_identity::generate_task_challenge,
            os_account_id,
            caller,
            &mut info
        )
    }

    fn generate_task_identity(
        &self,
        os_account_id: i32,
        caller: u32,
        mut info: TaskIdentityInfo,
    ) -> Result<TaskIdentity> {
        if let Err(code) = check_query_tool_permission(os_account_id, "generate_task_identity") {
            return macros_lib::log_throw_error!(code, "Permission denied");
        }
        // caller (uid) is resolved once by the stub and passed down.
        execute_with_metrics_single!(
            "generate_task_identity",
            task_identity::generate_task_identity,
            os_account_id,
            caller,
            &mut info
        )
    }

    fn revoke_task_identity(&self, os_account_id: i32, caller: u32, task_ids: Vec<String>) -> Result<()> {
        if let Err(code) = check_query_tool_permission(os_account_id, "revoke_task_identity") {
            return macros_lib::log_throw_error!(code, "Permission denied");
        }
        // caller (uid) is resolved once by the stub and passed down.
        execute_with_metrics_single!(
            "revoke_task_identity",
            task_identity::revoke_task_identities,
            os_account_id,
            caller,
            task_ids
        )
    }

    fn retrieve_auth_token_by_task_id(
        &self,
        os_account_id: i32,
        uid: u32,
        task_id: String,
    ) -> Result<Vec<u8>> {
        if let Err(code) = check_retrieve_auth_token_permission(os_account_id) {
            return macros_lib::log_throw_error!(code, "Permission denied");
        }
        // uid is the generating application's uid, passed directly as the store key.
        execute_with_metrics_single!(
            "retrieve_auth_token_by_task_id",
            task_identity::retrieve_auth_token_by_task_id,
            os_account_id,
            uid,
            &task_id
        )
    }
}

fn check_and_notify(
    os_account_id: i32,
    function_name: &str,
    check_fn: impl Fn() -> bool,
    error_msg: &str,
    error_code: ErrCode,
) -> std::result::Result<(), ErrCode> {
    if !check_fn() {
        loge!("{}", error_msg);
        notify_error(error_msg.to_string(), error_code as i32, os_account_id, function_name.to_string());
        return Err(error_code);
    }
    Ok(())
}

fn check_query_tool_permission(os_account_id: i32, function_name: &str) -> std::result::Result<(), ErrCode> {
    let permission = CString::new(QUERY_TOOL_PERMISSIONS).unwrap();
    check_and_notify(os_account_id, function_name, || unsafe { CheckPermission(permission.as_ptr()) },
        &format!("Permission denied! Need {}", QUERY_TOOL_PERMISSIONS), ErrCode::PermissionDenied)?;
    check_and_notify(os_account_id, function_name, || unsafe { CheckIsSystemHap() },
        "Caller is not system hap", ErrCode::NotSystemApp)?;
    Ok(())
}

/// Permission check for RetrieveAuthTokenByTaskId.
/// Requires: system SA caller, QUERY_TOOL_PERMISSIONS, INTERACT_ACROSS_LOCAL_ACCOUNTS.
fn check_retrieve_auth_token_permission(os_account_id: i32) -> std::result::Result<(), ErrCode> {
    let function_name = "retrieve_auth_token_by_task_id";
    let query_perm = CString::new(QUERY_TOOL_PERMISSIONS).unwrap();
    let cross_perm = CString::new(INTERACT_ACROSS_LOCAL_ACCOUNTS).unwrap();
    check_and_notify(os_account_id, function_name, || unsafe { CheckIsSystemSa() },
        "Caller is not system SA", ErrCode::NotSystemApp)?;
    check_and_notify(os_account_id, function_name, || unsafe { CheckPermission(query_perm.as_ptr()) },
        &format!("Permission denied! Need {}", QUERY_TOOL_PERMISSIONS), ErrCode::PermissionDenied)?;
    check_and_notify(os_account_id, function_name, || unsafe { CheckPermission(cross_perm.as_ptr()) },
        &format!("Permission denied! Need {}", INTERACT_ACROSS_LOCAL_ACCOUNTS), ErrCode::PermissionDenied)?;
    Ok(())
}

fn check_screen_lock_status(os_account_id: i32, message_json: &ylong_json::JsonValue) -> Result<()> {
    let need_unlock_value = &message_json[JSON_KEY_NEED_UNLOCK_SCREEN];
    if need_unlock_value == &ylong_json::JsonValue::Null {
        logi!("needUnlockScreen field not found, assuming not required");
        return Ok(());
    }

    let need_unlock_str = need_unlock_value.to_compact_string().map_err(|e| {
        loge!("check_screen_lock_status: needUnlockScreen extract failed: {}", e);
        macros_lib::SAFError::new(ErrCode::GeneralError, "needUnlockScreen extract failed".to_string())
    })?;

    let need_unlock = need_unlock_str.parse::<bool>().unwrap_or(true);
    if !need_unlock {
        return Ok(());
    }

    let mut is_locked: bool = false;
    let ret = cxx_is_screen_locked(os_account_id, &mut is_locked);
    if ret != 0 || is_locked {
        loge!("check_screen_lock_status: screen locked, ret={}, is_locked={}", ret, is_locked);
        return macros_lib::log_throw_error!(ErrCode::ScreenIsLocked, "Screen is locked");
    }

    Ok(())
}

fn verify_ticket_impl(os_account_id: i32, caller_id: &str, verify_info_str: &str) -> Result<Vec<CliInfo>> {
    let (ticket_info, message_json) = parse_verify_info_json_full(verify_info_str)?;
    // clone challenge before verify_single_ticket consumes ticket_info by value.
    let challenge = ticket_info.challenge.clone();
    verify_single_ticket(os_account_id, caller_id, ticket_info)?;
    check_and_consume_replay_challenge(caller_id, &challenge)?;
    check_ticket_time_validity_with_json(&message_json)?;
    check_screen_lock_status(os_account_id, &message_json)?;
    task_identity::verify_task_identity_and_consume(os_account_id, &message_json)?;
    extract_cli_infos_with_json(&message_json)
}

fn check_and_consume_replay_challenge(caller_id: &str, challenge: &str) -> Result<()> {
    if challenge.is_empty() {
        return macros_lib::log_throw_error!(ErrCode::ArgEmpty,
            "VerifyTicket: challenge is empty, caller={}", caller_id);
    }
    if !ticket_operation::challenge_store::global_challenge_store()
        .check_and_remove(caller_id, challenge) {
        return macros_lib::log_throw_error!(ErrCode::ReplayAttackDetected,
            "VerifyTicket: replay attack detected, challenge not found, caller={}", caller_id);
    }
    logi!("VerifyTicket: challenge consumed successfully, caller={}", caller_id);
    Ok(())
}

fn verify_single_ticket(os_account_id: i32, caller_id: &str, ticket_info: VerifyTicketInfo) -> Result<()> {
    let verify_res = ticket_operation::batch_verify_ticket(
        os_account_id, caller_id, DEFAULT_DOMAIN_ID, &[ticket_info]
    )?;

    if verify_res.is_empty() {
        macros_lib::log_throw_error!(ErrCode::GeneralError, "VerifyTicket: verify result is empty")
    } else if verify_res[0] != 0 {
        let err_code = ErrCode::try_from(verify_res[0] as u32).unwrap_or(ErrCode::GeneralError);
        macros_lib::log_throw_error!(err_code, "ticket verify failed, code={}", verify_res[0])
    } else {
        Ok(())
    }
}

fn check_ticket_time_validity_with_json(message_json: &ylong_json::JsonValue) -> Result<()> {
    if message_json == &ylong_json::JsonValue::Null {
        return macros_lib::log_throw_error!(ErrCode::ArgEmpty, "VerifyTicket: message field missing for time check");
    }
    let start_time = extract_json_u64(message_json, JSON_KEY_START_TIME)?;
    // ticketExpireTimeMs is a duration offset from startTime, not an absolute timestamp
    let expire_duration_time = extract_json_u64(message_json, JSON_KEY_TICKET_EXPIRE_TIME_MS)?;
    let expire_time = start_time.checked_add(expire_duration_time).ok_or_else(|| {
        loge!("VerifyTicket: expire_time overflow");
        macros_lib::SAFError::new(ErrCode::DataTypeMismatch, "expire_time overflow".to_string())
    })?;
    let now_ms =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
    if now_ms < start_time || now_ms > expire_time {
        macros_lib::log_throw_error!(
            ErrCode::TicketTimeInvalid,
            "VerifyTicket: ticket time invalid, now={}, start={}, expire={}",
            now_ms,
            start_time,
            expire_time
        )
    } else {
        Ok(())
    }
}

fn extract_json_u64(json: &ylong_json::JsonValue, key: &str) -> Result<u64> {
    let value = &json[key];
    if value == &ylong_json::JsonValue::Null {
        return macros_lib::log_throw_error!(ErrCode::ArgEmpty, "VerifyTicket: {} field missing", key);
    }
    let s = value.to_compact_string().map_err(|e| {
        loge!("VerifyTicket: {} extract failed: {}", key, e);
        macros_lib::SAFError::new(ErrCode::GeneralError, format!("{} extract failed", key))
    })?;
    s.parse::<u64>().map_err(|e| {
        loge!("VerifyTicket: {} parse u64 failed: {}", key, e);
        macros_lib::SAFError::new(ErrCode::DataTypeMismatch, format!("{} parse u64 failed", key))
    })
}

fn parse_verify_info_json_full(info_str: &str) -> Result<(VerifyTicketInfo, ylong_json::JsonValue)> {
    let json = ylong_json::JsonValue::from_text(info_str).map_err(|e| {
        macros_lib::log_and_into_saf_error!(ErrCode::ArgEmpty, "VerifyTicket: json parse failed: {}", e)
    })?;
    if json.try_as_object().map_or(true, |o| o.is_empty()) {
        return Err(macros_lib::log_and_into_saf_error!(ErrCode::ArgEmpty, "VerifyTicket: json object is empty"));
    }

    let raw_message = get_compact_json_value(&json, JSON_KEY_MESSAGE)?;
    let raw_challenge = get_compact_json_value(&json, JSON_KEY_CHALLENGE)?;
    let raw_ticket = get_compact_json_value(&json, JSON_KEY_TICKET)?;

    let message_json = ylong_json::JsonValue::from_text(&raw_message).map_err(|e| {
        loge!("VerifyTicket: message json parse failed: {}", e);
        macros_lib::SAFError::new(ErrCode::ArgEmpty, format!("message json parse failed: {}", e))
    })?;

    Ok((VerifyTicketInfo { message: raw_message, challenge: raw_challenge, ticket: raw_ticket }, message_json))
}

fn extract_cli_infos_with_json(message_json: &ylong_json::JsonValue) -> Result<Vec<CliInfo>> {
    if message_json == &ylong_json::JsonValue::Null {
        return macros_lib::log_throw_error!(
            ErrCode::ArgEmpty,
            "VerifyTicket: message field missing for cliInfos extraction"
        );
    }

    let caller_token_id = get_compact_json_value(message_json, JSON_KEY_CALLER_TOKEN_ID)?;

    let cli_infos_array = &message_json[JSON_KEY_CLI_INFOS];
    if cli_infos_array == &ylong_json::JsonValue::Null {
        return macros_lib::log_throw_error!(ErrCode::ArgEmpty, "VerifyTicket: cliInfos not found in message");
    }
    let arr = cli_infos_array.try_as_array().map_err(|e| {
        loge!("VerifyTicket: cliInfos not array: {}", e);
        macros_lib::SAFError::new(ErrCode::ArgEmpty, "cliInfos not array".to_string())
    })?;

    let mut result = Vec::with_capacity(arr.len());
    for item in arr.iter() {
        // ATM不解析这个json， 且ATM需要不带双引号的字符串，在此处帮助ATM删除双引号
        let cli_cmd_name = get_compact_json_value(item, JSON_KEY_CLI_CMD_NAME)?.trim_matches(STRING_QUOTE).to_string();
        let sub_cli_cmd_name =
            get_compact_json_value(item, JSON_KEY_SUB_CLI_CMD_NAME)?.trim_matches(STRING_QUOTE).to_string();
        let permission_list = extract_permission_list(item)?;
        result.push(CliInfo {
            caller_token_id: caller_token_id.clone(),
            cli_cmd_name,
            sub_cli_cmd_name,
            permission_list,
        });
    }
    Ok(result)
}

fn extract_permission_list(json: &ylong_json::JsonValue) -> Result<Vec<String>> {
    let perm_array = &json[JSON_KEY_PERMISSION_LIST];
    if perm_array == &ylong_json::JsonValue::Null {
        return macros_lib::log_throw_error!(ErrCode::ArgEmpty, "VerifyTicket: permissionList not found");
    }
    let arr = perm_array.try_as_array().map_err(|e| {
        loge!("VerifyTicket: permissionList not array: {}", e);
        macros_lib::SAFError::new(ErrCode::ArgEmpty, "permissionList not array".to_string())
    })?;
    let mut result = Vec::with_capacity(arr.len());
    for item in arr.iter() {
        let s = item.to_compact_string().map_err(|e| {
            loge!("VerifyTicket: permissionList item not string: {}", e);
            macros_lib::SAFError::new(ErrCode::DataTypeMismatch, "permissionList item not string".to_string())
        })?;
        result.push(s.replace(STRING_QUOTE, ""));
    }
    Ok(result)
}

pub(crate) fn validate_cli_cmd_infos(cli_cmd_infos: &[wrapper::ffi::CxxCommandInfo]) -> Result<()> {
    if cli_cmd_infos.is_empty() {
        return macros_lib::log_throw_error!(ErrCode::ArgEmpty, "cliCmdInfos is empty");
    }
    if cli_cmd_infos.len() > MAX_CLI_CMD_INFOS_COUNT {
        return macros_lib::log_throw_error!(ErrCode::InvalidArrayLen,
            "cliCmdInfos count {} exceeds max {}", cli_cmd_infos.len(), MAX_CLI_CMD_INFOS_COUNT);
    }
    for (i, cmd) in cli_cmd_infos.iter().enumerate() {
        if cmd.cmd_name.is_empty() {
            return macros_lib::log_throw_error!(ErrCode::InvalidArgument,
                "cliCmdInfos[{}].cmdName is empty", i);
        }
        if cmd.cmd_name.len() > MAX_CMD_NAME_LENGTH {
            return macros_lib::log_throw_error!(ErrCode::InvalidArgument,
                "cliCmdInfos[{}].cmdName length {} exceeds max {}", i, cmd.cmd_name.len(), MAX_CMD_NAME_LENGTH);
        }
        if cmd.sub_cmd.len() > MAX_CMD_NAME_LENGTH {
            return macros_lib::log_throw_error!(ErrCode::InvalidArgument,
                "cliCmdInfos[{}].subCmd length {} exceeds max {}", i, cmd.sub_cmd.len(), MAX_CMD_NAME_LENGTH);
        }
    }
    Ok(())
}

pub(crate) fn validate_ticket_expire_time_ms(ticket_expire_time_ms: i32) -> Result<()> {
    if !(0..=MAX_TICKET_EXPIRE_TIME_MS).contains(&ticket_expire_time_ms) {
        return macros_lib::log_throw_error!(ErrCode::InvalidArgument,
            "ticketExpireTimeMs {} exceeds max {}", ticket_expire_time_ms, MAX_TICKET_EXPIRE_TIME_MS);
    }
    Ok(())
}

pub(crate) fn filter_permission_results(
    results: &mut Vec<wrapper::ffi::CxxPermissionInfo>,
    has_ticket: bool,
) {
    if has_ticket {
        results.clear();
    } else {
        results.retain(|p| p.auth_status != AUTH_STATUS_AUTHORIZED);
    }
}

#[cfg(feature = "SAFTest")]
pub(crate) mod test_mocks {
    use std::sync::Mutex;
    use crate::wrapper::ffi::{CxxCommandInfo, CxxTicketQueryResult};

    static MOCK_PERMISSION_RESULT: Mutex<bool> = Mutex::new(true);
    static MOCK_CXX_RESULT: Mutex<Option<(i32, CxxTicketQueryResult)>> = Mutex::new(None);

    pub fn set_mock_permission(has_permission: bool) {
        *MOCK_PERMISSION_RESULT.lock().unwrap() = has_permission;
    }

    pub fn mock_check_permission() -> bool {
        *MOCK_PERMISSION_RESULT.lock().unwrap()
    }

    pub fn set_mock_cxx_result(ret: i32, result: CxxTicketQueryResult) {
        *MOCK_CXX_RESULT.lock().unwrap() = Some((ret, result));
    }

    pub fn mock_cxx_request_tool_ticket(
        _cli_cmd_infos: &Vec<CxxCommandInfo>,
        _ticket_expire_time_ms: i32,
        result: &mut CxxTicketQueryResult,
    ) -> i32 {
        let mock = MOCK_CXX_RESULT.lock().unwrap();
        if let Some((ret, mock_result)) = mock.as_ref() {
            *result = mock_result.clone();
            *ret
        } else {
            0
        }
    }

    pub fn reset_mocks() {
        *MOCK_PERMISSION_RESULT.lock().unwrap() = true;
        *MOCK_CXX_RESULT.lock().unwrap() = None;
    }
}

pub(crate) fn do_request_tool_ticket(
    cli_cmd_infos: Vec<wrapper::ffi::CxxCommandInfo>,
    ticket_expire_time_ms: i32,
) -> Result<wrapper::ffi::CxxTicketQueryResult> {
    #[cfg(feature = "SAFTest")]
    let has_permission = test_mocks::mock_check_permission();
    #[cfg(not(feature = "SAFTest"))]
    let has_permission = {
        let permission = CString::new(EXEC_PUBLIC_CLI_TOOL_PERMISSION).unwrap();
        unsafe { CheckPermission(permission.as_ptr()) }
    };

    if !has_permission {
        return macros_lib::log_throw_error!(ErrCode::PermissionDenied,
            "Permission denied! Need {}", EXEC_PUBLIC_CLI_TOOL_PERMISSION);
    }

    validate_cli_cmd_infos(&cli_cmd_infos)?;
    validate_ticket_expire_time_ms(ticket_expire_time_ms)?;

    let mut result = wrapper::ffi::CxxTicketQueryResult {
        permission_results: Vec::new(),
        has_ticket: false,
        ticket_message: String::new(),
        ticket_challenge: String::new(),
        ticket: String::new(),
    };

    #[cfg(feature = "SAFTest")]
    let ret = test_mocks::mock_cxx_request_tool_ticket(&cli_cmd_infos, ticket_expire_time_ms, &mut result);
    #[cfg(not(feature = "SAFTest"))]
    let ret = wrapper::ffi::CxxRequestToolTicket(&cli_cmd_infos, ticket_expire_time_ms, &mut result);

    if ret != 0 {
        let err_code = ErrCode::try_from(ret as u32).unwrap_or(ErrCode::GeneralError);
        return macros_lib::log_throw_error!(err_code, "CxxRequestToolTicket failed, ret={}", ret);
    }

    filter_permission_results(&mut result.permission_results, result.has_ticket);

    Ok(result)
}

pub(crate) fn do_query_static_cli_cmd_permissions(
    _os_account_id: i32,
    cmds: Vec<wrapper::ffi::CxxCommandInfo>,
    caller_token_id: u32,
) -> Result<Vec<wrapper::ffi::CxxCommandPermissionInfo>> {
    let permission = CString::new(QUERY_TOOL_PERMISSIONS).unwrap();
    if unsafe { !CheckPermission(permission.as_ptr()) } {
        return macros_lib::log_throw_error!(ErrCode::PermissionDenied,
            "Permission denied! Need {}", QUERY_TOOL_PERMISSIONS);
    }
    if unsafe { !CheckIsSystemHap() } {
        return macros_lib::log_throw_error!(ErrCode::NotSystemApp, "Caller is not system hap");
    }

    validate_cli_cmd_infos(&cmds)?;
    if caller_token_id == 0 {
        return macros_lib::log_throw_error!(ErrCode::InvalidArgument, "callerTokenId is invalid");
    }

    let mut result: Vec<wrapper::ffi::CxxCommandPermissionInfo> = Vec::new();
    let ret = wrapper::ffi::CxxQueryStaticCliCmdPermissions(&cmds, caller_token_id, &mut result);

    if ret != 0 {
        let err_code = ErrCode::try_from(ret as u32).unwrap_or(ErrCode::GeneralError);
        return macros_lib::log_throw_error!(err_code,
            "CxxQueryStaticCliCmdPermissions failed, ret={}", ret);
    }

    Ok(result)
}

#[cfg(feature = "SAFTest")]
/// stub for test
pub mod ut_core_service_lib_stub {
    include! {"../../../../test/secure_access_fence/unittest/ut_test/services/core_service/test_stub/ut_core_service_lib_stub.rs"}
}

#[cfg(feature = "SAFTest")]
/// stub for request_tool_ticket test
pub mod ut_request_tool_ticket_stub {
    include! {"../../../../test/secure_access_fence/unittest/ut_test/services/core_service/test_stub/ut_request_tool_ticket_stub.rs"}
}
