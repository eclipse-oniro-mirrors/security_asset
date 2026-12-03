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

//! Pure input validation for task identity parameters.
//! No side effects, no store/disk/crypto dependencies.
//! Called by stub.rs (IPC layer) for early interception and mod.rs (defense-in-depth).

use saf_definition::{macros_lib, ErrCode, ExecuteType, Result, TaskIdentityInfo};

use super::constants::{
    MAX_PATH_SEGMENT_LEN, MAX_AUTH_TOKEN_SIZE, MAX_ALLOWABLE_DURATION,
    DEFAULT_ALLOWABLE_DURATION, NO_LIMIT_ALLOWABLE_DURATION, MAX_REVOKE_TASK_IDS,
    PATH_TRAVERSAL_PATTERNS, INITIAL_WAKE_UP_TASK_ID,
};

/// Returns true if the taskId is the reserved initial-wakeup challenge marker.
pub fn is_from_initial_wake_up(task_id: &str) -> bool {
    task_id == INITIAL_WAKE_UP_TASK_ID
}

/// Checks if a string contains path traversal characters.
fn contains_path_traversal(segment: &str) -> bool {
    PATH_TRAVERSAL_PATTERNS.iter().any(|p| segment.contains(p))
}

/// Returns true for -1 (no limit) or a positive duration within the 24h cap.
pub(crate) fn is_valid_allowable_duration(duration: i32) -> bool {
    duration == NO_LIMIT_ALLOWABLE_DURATION || (duration > 0 && duration <= MAX_ALLOWABLE_DURATION)
}

/// Unified path segment validation for strings embedded in file paths (taskId, caller uid, etc.).
/// Checks: non-empty, length ≤256, no null byte, no path traversal patterns.
pub fn validate_path_segment(segment: &str) -> Result<()> {
    if segment.is_empty() {
        return macros_lib::log_throw_error!(ErrCode::InvalidArgument, "path segment is empty");
    }
    if segment.len() > MAX_PATH_SEGMENT_LEN {
        return macros_lib::log_throw_error!(ErrCode::InvalidArgument,
            "path segment too long: {}", segment.len());
    }
    if segment.contains('\0') {
        return macros_lib::log_throw_error!(ErrCode::InvalidArgument, "path segment contains null byte");
    }
    if contains_path_traversal(segment) {
        return macros_lib::log_throw_error!(ErrCode::InvalidArgument,
            "path segment contains traversal characters");
    }
    Ok(())
}

/// Validates TaskIdentityInfo:
/// - taskId path safety
/// - taskExpireTime: -1 (never) or positive; INSTANT cannot be -1
/// - authToken size ≤1024
/// - allowableDuration: 0 means not provided, defaults to 86400000; -1 means no limit (IAM INFINITE_DURATION); otherwise must be (0, 86400000] ms
///   (generate_task_identity later forces -1 for DELAYED tasks regardless of this value)
pub fn validate_task_id_info(info: &mut TaskIdentityInfo) -> Result<()> {
    validate_path_segment(&info.task_id)?;
    if info.task_expire_time < -1 {
        return macros_lib::log_throw_error!(ErrCode::InvalidArgument, "taskExpireTime must be -1 or greater");
    }
    if info.execute_type == ExecuteType::Instant && info.task_expire_time == -1 {
        return macros_lib::log_throw_error!(ErrCode::InvalidArgument,
            "taskExpireTime cannot be -1 for INSTANT tasks");
    }
    if info.auth_token.len() > MAX_AUTH_TOKEN_SIZE {
        return macros_lib::log_throw_error!(ErrCode::InvalidArgument,
            "authToken too large: {} > {}", info.auth_token.len(), MAX_AUTH_TOKEN_SIZE);
    }
    if info.allowable_duration == 0 {
        info.allowable_duration = DEFAULT_ALLOWABLE_DURATION;
    } else if !is_valid_allowable_duration(info.allowable_duration) {
        return macros_lib::log_throw_error!(ErrCode::InvalidArgument,
            "allowableDuration must be -1 (no limit) or in (0, 86400000] ms, got {}",
            info.allowable_duration);
    }
    Ok(())
}

/// Validates revoke parameters: array length 1~100, each non-empty taskId via validate_path_segment.
pub fn validate_revoke_params(task_ids: &[String]) -> Result<()> {
    if task_ids.is_empty() || task_ids.len() > MAX_REVOKE_TASK_IDS {
        return macros_lib::log_throw_error!(ErrCode::InvalidArgument,
            "taskIds count must be 1~{}, got {}", MAX_REVOKE_TASK_IDS, task_ids.len());
    }
    for tid in task_ids {
        if is_from_initial_wake_up(tid) {
            return macros_lib::log_throw_error!(ErrCode::InvalidArgument,
                "InitialWakeUp is a reserved task id");
        }
        validate_path_segment(tid)?;
    }
    Ok(())
}
