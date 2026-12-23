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

//! This module defines SAF-related data structures.

use std::collections::HashMap;

mod extension;
#[macro_use]
pub mod macros;
pub mod macros_lib;

impl_enum_trait! {
    /// An enum type containing the data type definitions for SAF attribute value.
    #[derive(Clone, Copy)]
    #[derive(Eq, PartialEq)]
    pub enum DataType {
        /// The data type of SAF attribute value is bool.
        Bool = 1 << 28,

        /// The data type of SAF attribute value is uint32.
        Number = 2 << 28,

        /// The data type of SAF attribute value is byte array.
        Bytes = 3 << 28,

        /// The data type of SAF attribute value is byte string.
        String = 4 << 28,

        /// The data type of SAF attribute value is string list.
        StringList = 5 << 28,

        /// The data type of SAF attribute value is number list.
        NumberList = 6 << 28,
    }
}

impl_tag_trait! {
    /// An emum type that indicates the tag of the SAF attribute.
    #[derive(Clone, Copy)]
    #[derive(Debug)]
    #[derive(Eq, Hash, PartialEq)]
    pub enum Tag {
        /// A tag whose value is a byte array indicating the authentication token after a user is verified.
        AuthToken = DataType::Bytes as isize | 0x01,

        /// A tag whose value is a byte array indicating the compation device id.
        CompationDeviceId = DataType::Bytes as isize | 0x02,

        /// A tag whose value is a number indicating the authentication trust level.
        AuthTrustLevel = DataType::Number as isize | 0x03,

        /// A tag whose value is a byte array indicating the device id.
        DeviceId = DataType::Bytes as isize | 0x04,

        /// A tag whose value is a byte array indicating the access bundle name.
        AccessBundleName = DataType::Bytes as isize | 0x05,

        /// A tag whose value is a byte array indicating the caller bundle name.
        CallerBundleName = DataType::Bytes as isize | 0x06,
    }
}

/// A type that indicates the secret or attribute value of an SAF tag.
#[derive(Clone)]
#[derive(Debug)]
#[derive(Eq, Hash, PartialEq)]
#[repr(C)]
pub enum Value {
    /// SAF attribute value, whose data type is bool.
    Bool(bool),

    /// SAF attribute value, whose data type is number.
    Number(u32),

    /// SAF attribute value, whose data type is byte array.
    Bytes(Vec<u8>),

    /// SAF attribute value, whose data type is string.
    String(String),

    /// SAF attribute value, whose data type is string list.
    StringList(Vec<String>),

    /// SAF attribute value, whose data type is number list.
    NumberList(Vec<i32>),
}

impl Drop for Value {
    fn drop(&mut self) {
        if let Value::Bytes(bytes) = self {
            bytes.fill(0);
        }
    }
}

/// A Map type containing tag-value pairs that describe the attributes of an SAF.
pub type SAFMap = HashMap<Tag, Value>;

impl_enum_trait! {
    /// An enum type containing the SAF error codes.
    #[derive(Clone, Copy)]
    #[derive(Debug)]
    #[derive(Eq, Hash, PartialEq)]
    pub enum ErrCode {
        /// Success.
        Success = 0,

        /// Evaluate deny.
        EvaluateDeny = 1,

        /// General error.
        GeneralError = 2,

        // ==================== IPC (0x10000) ====================
        /// The error code indicates that ipc write data failed.
        IpcWriteDataFail = 0x10001,

        /// The error code indicates that ipc read data failed.
        IpcReadDataFail = 0x10002,

        /// The error code indicates that ipc send request failed.
        IpcSendRequestFail = 0x10003,

        /// The error code indicates that ipc proxy failed.
        IpcProxyFail = 0x10004,

        /// The error code indicates that ipc error.
        IpcError = 0x10005,

        /// The error code indicates that invalid ipc code.
        IpcInvalidIpcCode = 0x10006,

        // ==================== SAMGR (0x12000) ====================
        /// The error code indicates that the SAF service is unavailable.
        ServiceUnavailable = 0x12001,

        /// The error code indicates that the service is stopping.
        ServiceIsStopping = 0x12002,

        // ==================== LIBDL (0x21000) ====================
        /// The error code indicates that dlopen failed.
        DlopenFail = 0x21001,

        /// The error code indicates that dlsym failed.
        DlsymFail = 0x21002,

        // ==================== ARGUMENT (0x30000) ====================
        /// The error code indicates that invalid array length.
        InvalidArrayLen = 0x30003,

        /// The error code indicates that null pointer.
        NullPtr = 0x30004,

        /// The error code indicates that argument is empty.
        ArgEmpty = 0x30019,

        /// The error code indicates that invalid os account id.
        InvalidOsAccountId = 0x3001A,

        /// The error code indicates that invalid plugin.
        InvalidPlugin = 0x3001B,

        /// The error code indicates that invalid argument.
        InvalidArgument = 0x3001C,

        /// The error code indicates that invalid argument size.
        InvalidArgSize = 0x3001D,

        // ==================== PERMISSION (0x32000) ====================
        /// The error code indicates that the caller doesn't have the permission.
        PermissionDenied = 0x32001,

        /// The error code indicates that the caller is not system application.
        NotSystemApp = 0x32002,

        /// The error code indicates that the permission does not exist on the device.
        PermissionNotExist = 0x32003,

        // ==================== COMMON (0x33000) ====================
        /// The error code indicates that data type mismatch.
        DataTypeMismatch = 0x33001,

        /// The error code indicates that hash map key not found.
        HashMapKeyNotFound = 0x33002,

        /// The error code indicates that base64 invalid length.
        Base64InvalidLen = 0x33003,

        /// The error code indicates that base64 invalid character.
        Base64InvalidChar = 0x33004,

        /// The error code indicates that json parse failed.
        JsonParseError = 0x33005,

        // ==================== CLI_TOOL (0x20000) ====================
        /// The error code indicates that the operation of calling Tool Service is failed.
        ToolError = 0x20001,

        // ==================== CRYPTO (0x18000) ====================
        /// The error code indicates that crypto operation failed.
        CryptoOperation = 0x18001,

        /// The error code indicates that invalid HMAC size.
        InvalidHmacSize = 0x18002,

        /// The error code indicates that invalid challenge size.
        InvalidChallengeSize = 0x18003,

        // ==================== PLUGIN (0x70000) ====================
        /// The error code indicates that create plugin manager failed.
        CreatePluginMgrFail = 0x70001,

        /// The error code indicates that plugin invalid event type.
        PluginInvalidEventType = 0x70002,

        /// The error code indicates that plugin not support.
        PluginNotSupport = 0x70003,

        // ==================== TICKET_OPERATION (0x71000) ====================
        /// The error code indicates that ticket key manager not support.
        TicketKeyMgrNotSupport = 0x71001,

        /// The error code indicates that ticket time is invalid.
        TicketTimeInvalid = 0x71002,

        /// The error code indicates that replay attack detected.
        ReplayAttackDetected = 0x71003,

        /// The error code indicates that challenge exceed.
        ChallengeLimitExceeded = 0x71004,

        /// The error code indicates that the task identity is not found.
        TaskIdentityNotFound = 0x71005,

        /// The error code indicates that the task identity is expired.
        TaskIdentityExpired = 0x71006,

        /// The error code indicates that the task identity is revoked.
        TaskIdentityRevoked = 0x71007,

        /// The error code indicates that the task identity is mismatched.
        TaskIdentityMismatch = 0x71008,

        // ==================== TRUSTED_RING (0x19000) ====================
        /// The error code indicates that network disconnected.
        NetworkDisconnected = 0x19003,

        /// The error code indicates that account not logged in.
        NotLoggedIn = 0x19004,

        /// The error code indicates that timeout.
        Timeout = 0x19006,

        /// The error code indicates that remote token expired.
        RemoteTokenExpired = 0x19007,

        /// The error code indicates that remote device untrusted.
        RemoteDeviceUntrusted = 0x19008,

        /// The error code indicates that lack auth token.
        LackAuthToken = 0x19009,

        /// The error code indicates that auth token is expired.
        AuthTokenIsExpired = 0x19010,

        // ==================== SCREEN_SERVICE (0x22000) ====================
        /// The error code indicates that screen service is unavailable.
        ScreenServiceIsUnavailable = 0x22001,

        /// The error code indicates that screen is locked.
        ScreenIsLocked = 0x22002,

        // ==================== DEVICE_MANAGER (0x23000) ====================
        /// The error code indicates that get udid failed
        GetUdidFailed = 0x23001,

        // ==================== FILE_OPERATION (0x24000) ====================
        /// The error code indicates that file operation failed.
        FileOperationError = 0x24001,
    }
}

/// A struct containing the SAF result code and error message.
#[derive(Clone, Debug)]
pub struct SAFError {
    /// Error code for error occurred.
    pub code: ErrCode,

    /// Error message for error occurred.
    pub msg: String,
}

/// Alias of the SAF result type.
pub type Result<T> = std::result::Result<T, SAFError>;

/// Expended abililty for HashMap.
pub trait Extension<K> {
    /// Insert an attribute into the collection.
    fn insert_attr(&mut self, key: K, value: impl Conversion);

    /// Get an attribute of bool type from the collection.
    fn get_bool_attr(&self, key: &K) -> Result<bool>;

    /// Get an attribute of enum type from the collection.
    fn get_enum_attr<T: TryFrom<u32, Error = SAFError>>(&self, key: &K) -> Result<T>;

    /// Get an attribute of number type from the collection.
    fn get_num_attr(&self, key: &K) -> Result<u32>;

    /// Get an attribute of bytes type from the collection.
    fn get_bytes_attr(&self, key: &K) -> Result<&Vec<u8>>;
}

/// Conversion between a specific type and the SAF Value type.
pub trait Conversion {
    /// Get the data type of SAF Enum type.
    fn data_type(&self) -> DataType;

    /// Convert the SAF Enum type to the Value variant.
    fn into_value(self) -> Value;
}

/// Verify emum type.
pub trait Verify {
    /// Transfer ipc code to enum.
    fn try_from_ipc_code(val: u32) -> Result<()>;
    /// Verify is correct enum.
    fn is_correct_enum(val: u32) -> bool;
}

// ============================================================================
// Enums
// ============================================================================

/// Operation type enum.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum OperationType {
    /// CLI operation type.
    Cli = 1,
    /// API operation type.
    Api = 2,
}

/// Role enum.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Role {
    /// Controller role.
    Controller = 1,
    /// Controlled role.
    Controlled = 2,
}

/// Grant type enum.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GrantType {
    /// Local grant.
    LocalGrant = 0x01,
    /// Remote grant.
    RemoteGrant = 0x02,
}

/// Remote grant status enum.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RemoteGrantStatus {
    /// Enable remote grant.
    Enable = 1,
    /// Disable remote grant.
    Disable = 2,
}
// ============================================================================
// Basic Structures
// ============================================================================

/// Command info structure.
#[derive(Debug, Clone)]
pub struct CommandInfo {
    /// Command name.
    pub cmd_name: String,
    /// Sub command.
    pub sub_cmd: String,
}

/// Operation info structure.
#[derive(Debug, Clone)]
pub struct OperationInfo {
    /// Operation type.
    pub operation_type: OperationType,
    /// CLI command info.
    pub cli_cmd_info: CommandInfo,
    /// Permission string.
    pub permission: String,
}

/// Verify ticket info structure (matching IDL definition).
#[derive(Debug, Clone)]
pub struct VerifyTicketInfo {
    /// Message for ticket.
    pub message: String,
    /// Challenge string.
    pub challenge: String,
    /// Ticket string.
    pub ticket: String,
}

/// CLI info structure (matching IDL definition).
#[derive(Debug, Clone)]
pub struct CliInfo {
    /// Caller token ID.
    pub caller_token_id: String,
    /// CLI command name.
    pub cli_cmd_name: String,
    /// Sub CLI command name.
    pub sub_cli_cmd_name: String,
    /// Permission list for the CLI command.
    pub permission_list: Vec<String>,
}

/// Remote control params structure.
#[derive(Debug, Clone)]
pub struct RemoteControlParams {
    /// Challenge string.
    pub challenge: String,
    /// Remote control ticket.
    pub remote_control_ticket: String,
    /// Controlled device name.
    pub controlled_device_name: String,
    /// Controller device name.
    pub controller_device_name: String,
    /// Sign verify message.
    pub sign_verify_msg: String,
}

/// Remote info structure.
#[derive(Debug, Clone)]
pub struct RemoteInfo {
    /// Role.
    pub role: Role,
    /// Remote ID.
    pub remote_id: String,
    /// Domain ID.
    pub domain_id: String,
    /// Remote control params.
    pub remote_control_params: RemoteControlParams,
}

/// Permission query structure.
#[derive(Debug, Clone)]
pub struct PermissionQuery {
    /// Operation info list.
    pub operation_info: Vec<OperationInfo>,
    /// Need ticket flag.
    pub need_ticket: bool,
    /// Ticket expire time in milliseconds.
    pub ticket_expire_time_ms: i32,
    /// Caller token ID.
    pub caller_token_id: i32,
    /// Domain ID.
    pub domain_id: String,
    /// Remote info.
    pub remote_info: RemoteInfo,
    /// Task identity (empty fields if absent).
    pub task_identity: TaskIdentity,
}

/// Task execution type enum.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ExecuteType {
    /// Instant execution.
    Instant = 1,
    /// Delayed execution.
    Delayed = 2,
}

impl ExecuteType {
    /// Parses the IPC / disk wire value into an `ExecuteType`.
    /// The discriminants are derived from the enum itself so IPC deserialization,
    /// disk record parsing and the NAPI-side `static_cast` share one source of
    /// truth; `None` means the value is not a valid execute type.
    pub fn from_wire_value(value: i32) -> Option<Self> {
        match value {
            x if x == Self::Instant as i32 => Some(Self::Instant),
            x if x == Self::Delayed as i32 => Some(Self::Delayed),
            _ => None,
        }
    }
}

/// Task identity info structure.
#[derive(Debug, Clone)]
pub struct TaskIdentityInfo {
    /// Task ID.
    pub task_id: String,
    /// Task expiration time in absolute epoch seconds.
    pub task_expire_time: i32,
    /// Task execution type.
    pub execute_type: ExecuteType,
    /// Whether screen-lock execution is allowed.
    pub allow_screen_lock_execution: bool,
    /// Allowable duration for delayed execution, in milliseconds:
    /// -1 (no limit), 0 (default 86400000) or (0, 86400000].
    /// DELAYED tasks are always treated as -1 (no limit) regardless of this value.
    pub allowable_duration: i32,
    /// IAM auth token bytes; empty when no authentication is required.
    pub auth_token: Vec<u8>,
}

impl Default for TaskIdentityInfo {
    fn default() -> Self {
        Self {
            task_id: String::new(),
            task_expire_time: 0,
            execute_type: ExecuteType::Instant,
            allow_screen_lock_execution: false,
            allowable_duration: 0,
            auth_token: Vec::new(),
        }
    }
}

/// Task identity structure.
#[derive(Debug, Clone, Default)]
pub struct TaskIdentity {
    /// Serialized task attributes JSON.
    pub task_attributes: String,
    /// Signed identity of the task.
    pub identity: String,
    /// Challenge bound to the task (empty for low-risk tasks).
    pub challenge: String,
}

// ============================================================================
// Remote Message Structures
// ============================================================================

/// Device ID header structure.
#[derive(Debug, Clone)]
pub struct DeviceIdHeader {
    /// Controller device ID.
    pub controller_device_id: String,
    /// Controlled device ID.
    pub controlled_device_id: String,
}

/// Remote message structure.
#[derive(Debug, Clone)]
pub struct RemoteMessage {
    /// Device info header.
    pub device_info: DeviceIdHeader,
    /// Remote auth message.
    pub remote_auth_message: String,
    /// Caller bundle name resolved from caller_token_id
    pub caller_bundle_name: String,
}

/// Remote auth package structure.
#[derive(Debug, Clone)]
pub struct RemoteAuthPackage {
    /// Remote message (JSON string in IDL, struct in Rust for convenience).
    pub remote_message: RemoteMessage,
    /// Challenge string.
    pub challenge: String,
    /// Ticket string.
    pub ticket: String,
}

// ============================================================================
// Controller Device Structures
// ============================================================================

/// Remote user auth item structure.
#[derive(Debug, Clone)]
pub struct RemoteUserAuthItem {
    /// Permission string.
    pub permission: String,
    /// Authentication result string.
    pub auth_result: String,
}

/// Remote user auth results structure.
#[derive(Debug, Clone)]
pub struct RemoteUserAuthResults {
    /// List of authentication result items.
    pub results: Vec<RemoteUserAuthItem>,
    /// Permission query associated with the authentication.
    pub permission_query: PermissionQuery,
}
