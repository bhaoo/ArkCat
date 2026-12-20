use crate::{get_config_path, get_record_path, get_userdata_dir};
use chrono::{SecondsFormat, Utc};
use reqwest::{Client, Method, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::PathBuf;
use std::time::Duration;
use tauri::command;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct AppConfigData {
    #[serde(default)]
    users: Vec<AppUser>,
    #[serde(default)]
    current_user: String,
    #[serde(default)]
    theme: String,
    #[serde(default)]
    update_seen_version: String,
    #[serde(default)]
    webdav: WebDavConfigData,
    #[serde(default)]
    webdav_state: HashMap<String, WebDavStateItem>,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct AppUser {
    #[serde(default)]
    key: String,
    #[serde(default)]
    uid: String,
    #[serde(default)]
    token: String,
    #[serde(default)]
    provider: String,
    #[serde(default, rename = "roleId")]
    role_id: Option<UserRoleMeta>,
    #[serde(default)]
    source: String,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct UserRoleMeta {
    #[serde(default)]
    server_id: String,
    #[serde(default)]
    server_name: String,
    #[serde(default)]
    nick_name: String,
    #[serde(default)]
    role_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WebDavConfigData {
    #[serde(default)]
    base_url: String,
    #[serde(default)]
    username: String,
    #[serde(default)]
    password: String,
    #[serde(default = "default_base_path")]
    base_path: String,
    #[serde(default)]
    auto_sync: bool,
    #[serde(default = "default_silent_auto_sync")]
    silent_auto_sync: bool,
}

impl Default for WebDavConfigData {
    fn default() -> Self {
        Self {
            base_url: String::new(),
            username: String::new(),
            password: String::new(),
            base_path: default_base_path(),
            auto_sync: false,
            silent_auto_sync: default_silent_auto_sync(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct WebDavStateItem {
    #[serde(default)]
    last_local_hash: String,
    #[serde(default)]
    last_remote_hash: String,
    #[serde(default)]
    last_sync_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct AccountBundle {
    #[serde(default)]
    schema_version: u32,
    #[serde(default)]
    account: BundleAccount,
    #[serde(default, rename = "updatedAt")]
    updated_at: String,
    #[serde(default)]
    records: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct BundleAccount {
    #[serde(default)]
    key: String,
    #[serde(default)]
    provider: String,
    #[serde(default)]
    uid: String,
    #[serde(default, rename = "roleId")]
    role_id: UserRoleMeta,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct ManifestFile {
    #[serde(default)]
    schema_version: u32,
    #[serde(default)]
    accounts: BTreeMap<String, ManifestEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct ManifestEntry {
    #[serde(default)]
    path: String,
    #[serde(default)]
    updated_at: String,
    #[serde(default)]
    content_hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebDavSyncResult {
    account_key: String,
    status: String,
    message: String,
    warning: Option<String>,
    local_changed: bool,
    manifest_updated: bool,
    updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebDavRestoreAccount {
    key: String,
    provider: String,
    uid: String,
    #[serde(rename = "roleId")]
    role_id: UserRoleMeta,
    updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebDavRestoreResult {
    restored: Vec<String>,
    current_user: String,
}

enum ManifestLoadState {
    Existing(ManifestFile, Option<String>),
    Missing,
    Invalid(Option<String>),
}

struct RemoteTextResponse {
    text: String,
    etag: Option<String>,
}

struct DownloadedAccount {
    #[allow(dead_code)]
    path: String,
    text: String,
    etag: Option<String>,
}

#[derive(Debug, Clone, Copy)]
enum PutCondition<'a> {
    Unconditional,
    IfMatch(&'a str),
    IfNoneMatchStar,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PutOutcome {
    Written,
    PreconditionFailed,
}

struct LocalStore {
    root: Option<PathBuf>,
}

impl LocalStore {
    fn default_app() -> Self {
        Self { root: None }
    }

    #[cfg(test)]
    fn from_root(root: PathBuf) -> Self {
        Self { root: Some(root) }
    }

    fn config_path(&self) -> Result<PathBuf, String> {
        match &self.root {
            Some(root) => {
                if !root.exists() {
                    fs::create_dir_all(root).map_err(|e| e.to_string())?;
                }
                Ok(root.join("config.json"))
            }
            None => get_config_path(),
        }
    }

    fn record_path(&self, user_key: &str) -> Result<PathBuf, String> {
        match &self.root {
            Some(root) => {
                let trimmed = user_key.trim();
                if trimmed.is_empty()
                    || trimmed.contains('/')
                    || trimmed.contains('\\')
                    || trimmed.contains("..")
                {
                    return Err("非法的账号标识".into());
                }
                let dir = root.join("gachaData").join(GAME_NAMESPACE);
                if !dir.exists() {
                    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                }
                Ok(dir.join(format!("{}.json", trimmed)))
            }
            None => get_record_path(user_key),
        }
    }

    fn conflicts_dir(&self) -> Result<PathBuf, String> {
        match &self.root {
            Some(root) => Ok(root.join("webdavConflicts")),
            None => Ok(get_userdata_dir()?.join("webdavConflicts")),
        }
    }
}

const MAX_CONCURRENT_PUT_RETRIES: usize = 3;
const LEGACY_MATCH_SECONDS: i64 = 3;

struct WebDavClient {
    client: Client,
    base_url: String,
    base_path: String,
    username: String,
    password: String,
}

fn default_base_path() -> String {
    "/arkcat".into()
}

fn default_silent_auto_sync() -> bool {
    true
}

fn normalize_string(value: &str) -> String {
    value.trim().to_string()
}

fn normalize_provider(value: &str) -> Result<String, String> {
    let provider = normalize_string(value);
    match provider.as_str() {
        "hypergryph" => Ok("hypergryph".into()),
        "gryphline" => Ok("gryphline".into()),
        _ if provider.is_empty() => Err("provider 字段不能为空".into()),
        _ => Err(format!("provider 字段无效：{}", provider)),
    }
}

fn normalize_base_path(value: &str) -> String {
    let raw = value.trim().replace('\\', "/");
    if raw.is_empty() || raw == "/" {
        return default_base_path();
    }

    let collapsed = raw.replace("//", "/");
    let mut path = if collapsed.starts_with('/') {
        collapsed
    } else {
        format!("/{}", collapsed)
    };
    while path.ends_with('/') && path.len() > 1 {
        path.pop();
    }
    path
}

fn now_iso_string() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn get_user_key(user: &AppUser) -> String {
    let key = normalize_string(&user.key);
    if !key.is_empty() {
        return key;
    }
    let role_id = user
        .role_id
        .as_ref()
        .map(|role| normalize_string(&role.role_id))
        .unwrap_or_default();
    let uid = normalize_string(&user.uid);
    if !uid.is_empty() && !role_id.is_empty() && role_id != uid {
        return format!("{}_{}", uid, role_id);
    }
    uid
}

fn normalize_user(user: &mut AppUser) -> Result<(), String> {
    user.uid = normalize_string(&user.uid);
    user.provider = normalize_provider(&user.provider)?;
    if user.source.trim().is_empty() {
        user.source = if user.token.trim().is_empty() {
            "log".into()
        } else {
            "login".into()
        };
    }
    if let Some(role) = user.role_id.as_mut() {
        role.server_id = normalize_string(&role.server_id);
        role.server_name = normalize_string(&role.server_name);
        role.nick_name = normalize_string(&role.nick_name);
        role.role_id = normalize_string(&role.role_id);
    }
    user.key = get_user_key(user);
    Ok(())
}

fn normalize_config(config: &mut AppConfigData) -> Result<(), String> {
    for user in config.users.iter_mut() {
        normalize_user(user)?;
    }
    config.webdav.base_url = normalize_string(&config.webdav.base_url);
    config.webdav.username = normalize_string(&config.webdav.username);
    config.webdav.base_path = normalize_base_path(&config.webdav.base_path);
    for state in config.webdav_state.values_mut() {
        state.last_local_hash = normalize_string(&state.last_local_hash);
        state.last_remote_hash = normalize_string(&state.last_remote_hash);
        state.last_sync_at = normalize_string(&state.last_sync_at);
    }
    Ok(())
}

fn load_config_data(store: &LocalStore) -> Result<AppConfigData, String> {
    let path = store.config_path()?;
    if !path.exists() {
        return Ok(AppConfigData::default());
    }

    let content = fs::read_to_string(path).map_err(|e| e.to_string())?;
    let mut config: AppConfigData = serde_json::from_str(&content).map_err(|e| e.to_string())?;
    normalize_config(&mut config)?;
    Ok(config)
}

fn save_config_data(store: &LocalStore, config: &AppConfigData) -> Result<(), String> {
    let path = store.config_path()?;
    let json = serde_json::to_string_pretty(config).map_err(|e| e.to_string())?;
    fs::write(path, json).map_err(|e| e.to_string())
}

fn load_local_record_value(store: &LocalStore, user_key: &str) -> Result<Value, String> {
    let path = store.record_path(user_key)?;
    if !path.exists() {
        return Ok(json!({
            "records": {}
        }));
    }

    let content = fs::read_to_string(path).map_err(|e| e.to_string())?;
    let data: Value = serde_json::from_str(&content).unwrap_or_else(|_| json!({}));
    if data.is_object() {
        Ok(data)
    } else {
        Ok(json!({
            "records": {}
        }))
    }
}

fn write_bundle_to_local_record(
    store: &LocalStore,
    user_key: &str,
    bundle: &AccountBundle,
) -> Result<(), String> {
    let path = store.record_path(user_key)?;
    let json = serde_json::to_string_pretty(bundle).map_err(|e| e.to_string())?;
    fs::write(path, json).map_err(|e| e.to_string())
}

fn default_manifest() -> ManifestFile {
    ManifestFile {
        schema_version: 1,
        accounts: BTreeMap::new(),
    }
}

fn build_bundle_account(user: &AppUser) -> Result<BundleAccount, String> {
    let role = user
        .role_id
        .clone()
        .ok_or_else(|| "当前账号缺少 roleId，无法写入 WebDAV".to_string())?;
    let role_id = normalize_string(&role.role_id);
    let provider = normalize_provider(&user.provider)?;
    if user.key.trim().is_empty() || user.uid.trim().is_empty() || role_id.is_empty() {
        return Err("当前账号缺少关键字段，无法写入 WebDAV".into());
    }

    Ok(BundleAccount {
        key: normalize_string(&user.key),
        provider,
        uid: normalize_string(&user.uid),
        role_id: UserRoleMeta {
            server_id: normalize_string(&role.server_id),
            server_name: normalize_string(&role.server_name),
            nick_name: normalize_string(&role.nick_name),
            role_id,
        },
    })
}

fn normalize_records_object(value: &Value) -> Value {
    match value.as_object() {
        Some(obj) => Value::Object(obj.clone()),
        None => Value::Object(Map::new()),
    }
}

fn build_local_bundle(store: &LocalStore, user: &AppUser) -> Result<AccountBundle, String> {
    let full_data = load_local_record_value(store, &user.key)?;
    let records = normalize_records_object(full_data.get("records").unwrap_or(&json!({})));
    let updated_at = full_data
        .get("updatedAt")
        .and_then(|value| value.as_str())
        .map(normalize_string)
        .filter(|value| !value.is_empty())
        .unwrap_or_else(now_iso_string);

    Ok(AccountBundle {
        schema_version: 1,
        account: build_bundle_account(user)?,
        updated_at,
        records,
    })
}

fn validate_bundle(bundle: &AccountBundle) -> Result<(), String> {
    if bundle.schema_version != 1 {
        return Err("schema_version 不受支持".into());
    }
    if normalize_string(&bundle.account.key).is_empty()
        || normalize_string(&bundle.account.uid).is_empty()
        || normalize_string(&bundle.account.role_id.role_id).is_empty()
    {
        return Err("账号文件缺少关键字段".into());
    }
    if !bundle.records.is_object() {
        return Err("账号文件结构损坏".into());
    }
    Ok(())
}

fn parse_bundle_text(text: &str) -> Result<AccountBundle, String> {
    let mut bundle: AccountBundle = serde_json::from_str(text).map_err(|e| e.to_string())?;
    bundle.account.provider = normalize_provider(&bundle.account.provider)?;
    bundle.account.key = normalize_string(&bundle.account.key);
    bundle.account.uid = normalize_string(&bundle.account.uid);
    bundle.account.role_id.role_id = normalize_string(&bundle.account.role_id.role_id);
    bundle.account.role_id.nick_name = normalize_string(&bundle.account.role_id.nick_name);
    bundle.account.role_id.server_id = normalize_string(&bundle.account.role_id.server_id);
    bundle.account.role_id.server_name = normalize_string(&bundle.account.role_id.server_name);
    bundle.updated_at = normalize_string(&bundle.updated_at);
    bundle.records = normalize_records_object(&bundle.records);
    validate_bundle(&bundle)?;
    Ok(bundle)
}

fn bundle_to_value(bundle: &AccountBundle) -> Value {
    serde_json::to_value(bundle).unwrap_or_else(|_| json!({}))
}

fn bundle_to_remote_value(bundle: &AccountBundle) -> Value {
    json!({
        "schema_version": bundle.schema_version,
        "account": bundle.account.clone(),
        "updatedAt": bundle.updated_at.clone(),
        "records": bundle.records.clone(),
    })
}

fn bundle_to_hash_value(bundle: &AccountBundle) -> Value {
    json!({
        "schema_version": bundle.schema_version,
        "account": bundle.account.clone(),
        "records": bundle.records.clone(),
    })
}

fn bundle_has_records(bundle: &AccountBundle) -> bool {
    bundle
        .records
        .as_object()
        .map(|obj| !obj.is_empty())
        .unwrap_or(false)
}

fn write_stable_json(value: &Value, output: &mut String) -> Result<(), String> {
    match value {
        Value::Null => output.push_str("null"),
        Value::Bool(flag) => output.push_str(if *flag { "true" } else { "false" }),
        Value::Number(number) => output.push_str(&number.to_string()),
        Value::String(text) => {
            output.push_str(&serde_json::to_string(text).map_err(|e| e.to_string())?)
        }
        Value::Array(items) => {
            output.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    output.push(',');
                }
                write_stable_json(item, output)?;
            }
            output.push(']');
        }
        Value::Object(map) => {
            output.push('{');
            let mut keys: Vec<_> = map.keys().cloned().collect();
            keys.sort();
            for (index, key) in keys.iter().enumerate() {
                if index > 0 {
                    output.push(',');
                }
                output.push_str(&serde_json::to_string(key).map_err(|e| e.to_string())?);
                output.push(':');
                if let Some(item) = map.get(key) {
                    write_stable_json(item, output)?;
                } else {
                    output.push_str("null");
                }
            }
            output.push('}');
        }
    }
    Ok(())
}

fn bundle_hash(bundle: &AccountBundle) -> Result<String, String> {
    let value = bundle_to_hash_value(bundle);
    let mut stable = String::new();
    write_stable_json(&value, &mut stable)?;
    let mut hasher = Sha256::new();
    hasher.update(stable.as_bytes());
    let digest = hasher.finalize();
    let hash = digest
        .iter()
        .map(|byte| format!("{:02x}", byte))
        .collect::<String>();
    Ok(format!("sha256:{}", hash))
}

fn value_is_meaningful(value: &Value) -> bool {
    if value.is_null() {
        return false;
    }
    if let Some(text) = value.as_str() {
        return !text.trim().is_empty();
    }
    true
}

fn record_score(value: &Value) -> usize {
    value
        .as_object()
        .map(|obj| {
            obj.values()
                .filter(|item| value_is_meaningful(item))
                .count()
        })
        .unwrap_or(0)
}

fn ak_source_rank(value: &Value) -> u8 {
    match value.get("source").and_then(|v| v.as_str()).unwrap_or("") {
        "api" => 2,
        "import" => 1,
        _ => 0,
    }
}

fn is_legacy_record(value: &Value) -> bool {
    value.get("source").and_then(|v| v.as_str()) == Some("legacy")
}

fn is_ak_core_record_field(key: &str) -> bool {
    matches!(key, "poolId" | "charId" | "rarity" | "gachaTs" | "tsSec" | "pos")
}

fn is_ak_flexible_record_field(key: &str) -> bool {
    matches!(key, "key" | "charName" | "poolName" | "category" | "source" | "isNew")
}

fn pick_better_ak_record(current: &Value, candidate: &Value) -> Value {
    let rc = ak_source_rank(current);
    let rn = ak_source_rank(candidate);
    if rn != rc {
        return if rn > rc {
            candidate.clone()
        } else {
            current.clone()
        };
    }
    if record_score(candidate) > record_score(current) {
        candidate.clone()
    } else {
        current.clone()
    }
}

fn merge_compatible_ak_records(current: &Value, candidate: &Value) -> Option<Value> {
    let current_obj = current.as_object()?;
    let candidate_obj = candidate.as_object()?;

    let both_api = ak_source_rank(current) == 2 && ak_source_rank(candidate) == 2;

    for key in current_obj.keys().chain(candidate_obj.keys()) {
        if is_ak_core_record_field(key) {
            if let (Some(a), Some(b)) = (current_obj.get(key), candidate_obj.get(key)) {
                if value_is_meaningful(a) && value_is_meaningful(b) && a != b {
                    return None;
                }
            }
            continue;
        }

        if key == "isNew" {
            if both_api {
                if let (Some(a), Some(b)) = (current_obj.get(key), candidate_obj.get(key)) {
                    if a != b {
                        return None;
                    }
                }
            }
            continue;
        }

        if is_ak_flexible_record_field(key) {
            continue;
        }

        if let (Some(a), Some(b)) = (current_obj.get(key), candidate_obj.get(key)) {
            if value_is_meaningful(a) && value_is_meaningful(b) && a != b {
                return None;
            }
        }
    }

    let mut merged = pick_better_ak_record(current, candidate);
    let other = if merged == *current {
        candidate_obj
    } else {
        current_obj
    };
    if let Some(merged_obj) = merged.as_object_mut() {
        for (key, value) in other {
            if key == "source" || !value_is_meaningful(value) {
                continue;
            }
            let should_fill = match merged_obj.get(key) {
                None => true,
                Some(existing) => !value_is_meaningful(existing),
            };
            if should_fill {
                merged_obj.insert(key.clone(), value.clone());
            }
        }
    }
    Some(merged)
}

fn extract_ts_sec(value: &Value) -> Option<i64> {
    if let Some(ts_sec) = value.get("tsSec") {
        if let Some(n) = ts_sec.as_i64() {
            return Some(n);
        }
        if let Some(s) = ts_sec.as_str() {
            if let Ok(n) = s.trim().parse::<i64>() {
                return Some(n);
            }
        }
    }
    if let Some(gacha_ts) = value.get("gachaTs") {
        if let Some(n) = gacha_ts.as_i64() {
            return Some(n / 1000);
        }
        if let Some(s) = gacha_ts.as_str() {
            if let Ok(n) = s.trim().parse::<i64>() {
                return Some(n / 1000);
            }
        }
    }
    None
}

fn ak_batch_signature(batch: &[&Value]) -> String {
    let mut parts: Vec<String> = batch
        .iter()
        .map(|item| {
            let char_name = item.get("charName").and_then(|v| v.as_str()).unwrap_or("");
            let rarity = item
                .get("rarity")
                .and_then(|v| v.as_i64())
                .map(|n| n.to_string())
                .unwrap_or_else(|| "0".to_string());
            format!("{}/{}", char_name, rarity)
        })
        .collect();
    parts.sort();
    parts.join("|")
}

fn is_legacy_batch_covered_by_modern(
    second: i64,
    legacy_batch: &[&Value],
    modern_by_second: &HashMap<i64, Vec<&Value>>,
) -> bool {
    if modern_by_second.contains_key(&second) {
        return true;
    }
    if legacy_batch.len() < 2 {
        return false;
    }
    let sig = ak_batch_signature(legacy_batch);
    for delta in 1..=LEGACY_MATCH_SECONDS {
        for candidate_sec in [second - delta, second + delta] {
            if let Some(modern_batch) = modern_by_second.get(&candidate_sec) {
                if modern_batch.len() == legacy_batch.len()
                    && ak_batch_signature(modern_batch) == sig
                {
                    return true;
                }
            }
        }
    }
    false
}

fn merge_ak_records_map(local: &Value, remote: &Value) -> Result<Value, String> {
    let mut combined = Map::new();
    if let Some(obj) = local.as_object() {
        for (k, v) in obj {
            combined.insert(k.clone(), v.clone());
        }
    }
    if let Some(obj) = remote.as_object() {
        for (k, v) in obj {
            match combined.get(k) {
                Some(existing) => {
                    let chosen = merge_compatible_ak_records(existing, v)
                        .ok_or_else(|| format!("抽卡记录 ({}) 存在字段差异", k))?;
                    combined.insert(k.clone(), chosen);
                }
                None => {
                    combined.insert(k.clone(), v.clone());
                }
            }
        }
    }

    let mut modern_entries = Map::new();
    let mut legacy_entries: Vec<(String, Value)> = Vec::new();
    for (k, v) in combined {
        if is_legacy_record(&v) {
            legacy_entries.push((k, v));
        } else {
            modern_entries.insert(k, v);
        }
    }

    if legacy_entries.is_empty() || modern_entries.is_empty() {
        for (k, v) in legacy_entries {
            modern_entries.insert(k, v);
        }
        return Ok(Value::Object(modern_entries));
    }

    let mut modern_by_second: HashMap<i64, Vec<&Value>> = HashMap::new();
    for value in modern_entries.values() {
        if let Some(sec) = extract_ts_sec(value) {
            modern_by_second.entry(sec).or_default().push(value);
        }
    }

    let mut legacy_by_second: HashMap<i64, Vec<usize>> = HashMap::new();
    let mut legacy_without_ts: Vec<usize> = Vec::new();
    for (idx, (_, value)) in legacy_entries.iter().enumerate() {
        if let Some(sec) = extract_ts_sec(value) {
            legacy_by_second.entry(sec).or_default().push(idx);
        } else {
            legacy_without_ts.push(idx);
        }
    }

    let mut keep_indices = BTreeSet::new();
    for idx in legacy_without_ts {
        keep_indices.insert(idx);
    }
    for (sec, indices) in legacy_by_second {
        let batch: Vec<&Value> = indices.iter().map(|&idx| &legacy_entries[idx].1).collect();
        if !is_legacy_batch_covered_by_modern(sec, &batch, &modern_by_second) {
            for idx in indices {
                keep_indices.insert(idx);
            }
        }
    }

    for (idx, (k, v)) in legacy_entries.into_iter().enumerate() {
        if keep_indices.contains(&idx) {
            modern_entries.insert(k, v);
        }
    }

    Ok(Value::Object(modern_entries))
}

fn bundle_has_fields_missing_from(source: &AccountBundle, target: &AccountBundle) -> bool {
    match merge_ak_records_map(&target.records, &source.records) {
        Ok(merged) => merged != target.records,
        Err(_) => true,
    }
}

fn choose_recent_non_empty(primary: &str, secondary: &str) -> String {
    let primary = normalize_string(primary);
    if !primary.is_empty() {
        return primary;
    }
    normalize_string(secondary)
}

fn merge_account_meta(
    local: &BundleAccount,
    remote: &BundleAccount,
    local_updated_at: &str,
    remote_updated_at: &str,
) -> BundleAccount {
    let prefer_remote_name = remote_updated_at >= local_updated_at;
    let (primary_name, secondary_name) = if prefer_remote_name {
        (&remote.role_id.nick_name, &local.role_id.nick_name)
    } else {
        (&local.role_id.nick_name, &remote.role_id.nick_name)
    };

    BundleAccount {
        key: local.key.clone(),
        provider: local.provider.clone(),
        uid: local.uid.clone(),
        role_id: UserRoleMeta {
            role_id: local.role_id.role_id.clone(),
            nick_name: choose_recent_non_empty(primary_name, secondary_name),
            server_id: choose_recent_non_empty(&remote.role_id.server_id, &local.role_id.server_id),
            server_name: choose_recent_non_empty(
                &remote.role_id.server_name,
                &local.role_id.server_name,
            ),
        },
    }
}

fn validate_identity(local: &AccountBundle, remote: &AccountBundle) -> Result<(), String> {
    if local.account.key != remote.account.key {
        return Err("key 不一致".into());
    }
    if local.account.uid != remote.account.uid {
        return Err("UID 不一致".into());
    }
    if local.account.provider != remote.account.provider {
        return Err("provider 不一致".into());
    }
    if local.account.role_id.role_id != remote.account.role_id.role_id {
        return Err("roleId 不一致".into());
    }
    Ok(())
}

fn validate_record_conflicts(local: &AccountBundle, remote: &AccountBundle) -> Result<(), String> {
    merge_ak_records_map(&local.records, &remote.records)?;
    Ok(())
}

fn merge_bundles(local: &AccountBundle, remote: &AccountBundle) -> Result<AccountBundle, String> {
    validate_identity(local, remote)?;
    let records = merge_ak_records_map(&local.records, &remote.records)?;
    Ok(AccountBundle {
        schema_version: 1,
        account: merge_account_meta(
            &local.account,
            &remote.account,
            &local.updated_at,
            &remote.updated_at,
        ),
        updated_at: now_iso_string(),
        records,
    })
}

fn save_conflict_snapshots(
    store: &LocalStore,
    user_key: &str,
    local_value: &Value,
    remote_value: &Value,
) -> Result<(), String> {
    let dir = store.conflicts_dir()?;
    if !dir.exists() {
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    }

    let local_path = dir.join(format!("{}.local.json", user_key));
    let remote_path = dir.join(format!("{}.remote.json", user_key));
    let local_json = serde_json::to_string_pretty(local_value).map_err(|e| e.to_string())?;
    let remote_json = serde_json::to_string_pretty(remote_value).map_err(|e| e.to_string())?;
    fs::write(local_path, local_json).map_err(|e| e.to_string())?;
    fs::write(remote_path, remote_json).map_err(|e| e.to_string())?;
    Ok(())
}

fn build_manifest_entry(game: &str, bundle: &AccountBundle) -> Result<ManifestEntry, String> {
    Ok(ManifestEntry {
        path: account_relative_path(game, &bundle.account.key),
        updated_at: bundle.updated_at.clone(),
        content_hash: bundle_hash(bundle)?,
    })
}

fn build_manifest_from_bundles(game: &str, bundles: &[AccountBundle]) -> Result<ManifestFile, String> {
    let mut manifest = default_manifest();
    for bundle in bundles {
        manifest
            .accounts
            .insert(bundle.account.key.clone(), build_manifest_entry(game, bundle)?);
    }
    Ok(manifest)
}

fn upsert_user_from_bundle(
    config: &mut AppConfigData,
    bundle: &AccountBundle,
    restored: bool,
) -> Result<(), String> {
    let key = bundle.account.key.clone();
    if let Some(user) = config
        .users
        .iter_mut()
        .find(|item| get_user_key(item) == key)
    {
        let preserved_token = user.token.clone();
        let preserved_source = normalize_string(&user.source);
        user.key = key.clone();
        user.uid = bundle.account.uid.clone();
        user.provider = bundle.account.provider.clone();
        user.role_id = Some(bundle.account.role_id.clone());
        user.token = preserved_token;
        user.source = preserved_source;

        if user.source.trim().is_empty() {
            let has_token = !normalize_string(&user.token).is_empty();
            user.source = if restored {
                if has_token {
                    "login".into()
                } else {
                    "remote".into()
                }
            } else if has_token {
                "login".into()
            } else {
                "log".into()
            };
        }
        normalize_user(user)?;
        return Ok(());
    }

    let mut user = AppUser {
        key: key.clone(),
        uid: bundle.account.uid.clone(),
        token: String::new(),
        provider: bundle.account.provider.clone(),
        role_id: Some(bundle.account.role_id.clone()),
        source: "remote".into(),
        extra: Map::new(),
    };
    normalize_user(&mut user)?;
    config.users.push(user);
    Ok(())
}

const GAME_NAMESPACE: &str = "arknights";

fn game_root_relative_path(game: &str) -> String {
    normalize_string(game).trim_matches('/').to_string()
}

fn game_manifest_relative_path(game: &str) -> String {
    format!("{}/manifest.json", game_root_relative_path(game))
}

fn game_accounts_dir_relative_path(game: &str) -> String {
    format!("{}/accounts", game_root_relative_path(game))
}

fn account_relative_path(game: &str, user_key: &str) -> String {
    format!("{}/{}.json", game_accounts_dir_relative_path(game), user_key)
}

fn is_game_account_path(game: &str, relative_path: &str) -> bool {
    let prefix = format!("{}/", game_accounts_dir_relative_path(game));
    let normalized = relative_path.trim().trim_start_matches('/');
    let Some(filename) = normalized.strip_prefix(&prefix) else {
        return false;
    };
    !filename.is_empty() && !filename.contains('/') && filename.ends_with(".json")
}

impl WebDavClient {
    fn new(config: &WebDavConfigData) -> Result<Self, String> {
        let base_url = normalize_string(&config.base_url)
            .trim_end_matches('/')
            .to_string();
        let username = normalize_string(&config.username);
        let password = config.password.clone();
        let base_path = normalize_base_path(&config.base_path);

        if base_url.is_empty() || username.is_empty() || password.is_empty() || base_path.is_empty()
        {
            return Err("请先填写完整的 WebDAV 配置".into());
        }

        let client = Client::builder()
            .timeout(Duration::from_secs(20))
            .user_agent("arkcat/webdav")
            .build()
            .map_err(|e| e.to_string())?;

        Ok(Self {
            client,
            base_url,
            base_path,
            username,
            password,
        })
    }

    fn url_for_absolute_path(&self, path: &str) -> String {
        format!("{}{}", self.base_url, path)
    }

    fn url_for_relative(&self, relative_path: &str) -> String {
        let relative_path = relative_path.trim_start_matches('/');
        if relative_path.is_empty() {
            self.url_for_absolute_path(&self.base_path)
        } else {
            self.url_for_absolute_path(&format!("{}/{}", self.base_path, relative_path))
        }
    }

    fn root_url_path(&self) -> String {
        let root_url = self.url_for_relative("");
        if let Ok(url) = reqwest::Url::parse(&root_url) {
            return url.path().trim_end_matches('/').to_string();
        }
        self.base_path.trim_end_matches('/').to_string()
    }

    async fn send(&self, method: Method, url: String) -> Result<reqwest::Response, String> {
        self.client
            .request(method, url)
            .basic_auth(&self.username, Some(&self.password))
            .send()
            .await
            .map_err(|e| e.to_string())
    }

    async fn propfind_exists_absolute(&self, absolute_path: &str) -> Result<bool, String> {
        let method = Method::from_bytes(b"PROPFIND").map_err(|e| e.to_string())?;
        let response = self
            .client
            .request(method, self.url_for_absolute_path(absolute_path))
            .basic_auth(&self.username, Some(&self.password))
            .header("Depth", "0")
            .header("Content-Type", "application/xml; charset=utf-8")
            .body(r#"<?xml version="1.0" encoding="utf-8"?><d:propfind xmlns:d="DAV:"><d:prop><d:displayname /></d:prop></d:propfind>"#)
            .send()
            .await
            .map_err(|e| e.to_string())?;

        match response.status() {
            StatusCode::OK | StatusCode::MULTI_STATUS => Ok(true),
            StatusCode::NOT_FOUND => Ok(false),
            status => Err(format!("PROPFIND {} 失败: {}", absolute_path, status)),
        }
    }

    async fn ensure_collection_absolute(&self, absolute_path: &str) -> Result<(), String> {
        if self.propfind_exists_absolute(absolute_path).await? {
            return Ok(());
        }

        let method = Method::from_bytes(b"MKCOL").map_err(|e| e.to_string())?;
        let response = self
            .client
            .request(method, self.url_for_absolute_path(absolute_path))
            .basic_auth(&self.username, Some(&self.password))
            .send()
            .await
            .map_err(|e| e.to_string())?;

        match response.status() {
            StatusCode::CREATED
            | StatusCode::OK
            | StatusCode::NO_CONTENT
            | StatusCode::METHOD_NOT_ALLOWED => Ok(()),
            status => {
                if self.propfind_exists_absolute(absolute_path).await? {
                    return Ok(());
                }
                Err(format!("初始化目录失败 {}: {}", absolute_path, status))
            }
        }
    }

    async fn ensure_relative_collection(&self, relative_dir: &str) -> Result<(), String> {
        let mut current = self.base_path.trim_end_matches('/').to_string();
        for segment in relative_dir
            .trim_matches('/')
            .split('/')
            .filter(|item| !item.is_empty())
        {
            current.push('/');
            current.push_str(segment);
            self.ensure_collection_absolute(&current).await?;
        }
        Ok(())
    }

    async fn ensure_parent_collections_relative(&self, relative_path: &str) -> Result<(), String> {
        let trimmed = relative_path.trim().trim_start_matches('/');
        if let Some((parent, _)) = trimmed.rsplit_once('/') {
            if !parent.is_empty() {
                self.ensure_relative_collection(parent).await?;
            }
        }
        Ok(())
    }

    async fn ensure_structure(&self, game: &str) -> Result<(), String> {
        for path in collection_paths_for_structure(&self.base_path, game) {
            self.ensure_collection_absolute(&path).await?;
        }
        Ok(())
    }

    async fn get_text_with_etag_relative(
        &self,
        relative_path: &str,
    ) -> Result<Option<RemoteTextResponse>, String> {
        let response = self
            .send(Method::GET, self.url_for_relative(relative_path))
            .await?;
        match response.status() {
            StatusCode::OK => {
                let etag = response
                    .headers()
                    .get("etag")
                    .and_then(|v| v.to_str().ok())
                    .map(normalize_string)
                    .filter(|v| !v.is_empty());
                let text = response.text().await.map_err(|e| e.to_string())?;
                Ok(Some(RemoteTextResponse { text, etag }))
            }
            StatusCode::NOT_FOUND => Ok(None),
            status => Err(format!("GET {} 失败: {}", relative_path, status)),
        }
    }

    async fn get_text_relative(&self, relative_path: &str) -> Result<Option<String>, String> {
        Ok(self
            .get_text_with_etag_relative(relative_path)
            .await?
            .map(|res| res.text))
    }

    async fn send_put_json(
        &self,
        relative_path: &str,
        body: String,
        condition: PutCondition<'_>,
    ) -> Result<StatusCode, String> {
        let mut request = self
            .client
            .request(Method::PUT, self.url_for_relative(relative_path))
            .basic_auth(&self.username, Some(&self.password))
            .header("Content-Type", "application/json; charset=utf-8");

        match condition {
            PutCondition::Unconditional => {}
            PutCondition::IfMatch(etag) => {
                request = request.header("If-Match", etag);
            }
            PutCondition::IfNoneMatchStar => {
                request = request.header("If-None-Match", "*");
            }
        }

        let response = request.body(body).send().await.map_err(|e| e.to_string())?;
        Ok(response.status())
    }

    async fn put_json_relative_conditional<T: Serialize>(
        &self,
        relative_path: &str,
        payload: &T,
        condition: PutCondition<'_>,
    ) -> Result<PutOutcome, String> {
        let body = serde_json::to_string_pretty(payload).map_err(|e| e.to_string())?;
        let mut active_condition = condition;
        let mut status = self
            .send_put_json(relative_path, body.clone(), active_condition)
            .await?;

        if status == StatusCode::CONFLICT {
            self.ensure_parent_collections_relative(relative_path).await?;
            status = self
                .send_put_json(relative_path, body.clone(), active_condition)
                .await?;
        }

        if status == StatusCode::NOT_IMPLEMENTED
            && matches!(active_condition, PutCondition::IfNoneMatchStar)
        {
            active_condition = PutCondition::Unconditional;
            status = self
                .send_put_json(relative_path, body, active_condition)
                .await?;
        }

        match status {
            StatusCode::OK | StatusCode::CREATED | StatusCode::NO_CONTENT => Ok(PutOutcome::Written),
            StatusCode::PRECONDITION_FAILED => Ok(PutOutcome::PreconditionFailed),
            status => Err(format!("PUT {} 失败: {}", relative_path, status)),
        }
    }

    async fn load_manifest_state(&self, game: &str) -> Result<ManifestLoadState, String> {
        let manifest_path = game_manifest_relative_path(game);
        let Some(resp) = self.get_text_with_etag_relative(&manifest_path).await? else {
            return Ok(ManifestLoadState::Missing);
        };

        match serde_json::from_str::<ManifestFile>(&resp.text) {
            Ok(mut manifest) => {
                if manifest.schema_version == 0 {
                    manifest.schema_version = 1;
                }
                Ok(ManifestLoadState::Existing(manifest, resp.etag))
            }
            Err(_) => Ok(ManifestLoadState::Invalid(resp.etag)),
        }
    }

    async fn download_account_for_key(
        &self,
        game: &str,
        user_key: &str,
        manifest: Option<&ManifestFile>,
    ) -> Result<Option<DownloadedAccount>, String> {
        let mut candidate_paths = Vec::new();
        if let Some(manifest) = manifest {
            if let Some(entry) = manifest.accounts.get(user_key) {
                let path = normalize_string(&entry.path)
                    .trim_start_matches('/')
                    .to_string();
                if is_game_account_path(game, &path) {
                    candidate_paths.push(path);
                }
            }
        }

        let default_path = account_relative_path(game, user_key);
        if !candidate_paths.iter().any(|path| path == &default_path) {
            candidate_paths.push(default_path);
        }

        for path in candidate_paths {
            if let Some(resp) = self.get_text_with_etag_relative(&path).await? {
                return Ok(Some(DownloadedAccount {
                    path,
                    text: resp.text,
                    etag: resp.etag,
                }));
            }
        }

        Ok(None)
    }

    async fn scan_account_paths(&self, game: &str) -> Result<Vec<String>, String> {
        let accounts_dir = game_accounts_dir_relative_path(game);
        let method = Method::from_bytes(b"PROPFIND").map_err(|e| e.to_string())?;
        let response = self
            .client
            .request(method, self.url_for_relative(&accounts_dir))
            .basic_auth(&self.username, Some(&self.password))
            .header("Depth", "1")
            .header("Content-Type", "application/xml; charset=utf-8")
            .body(r#"<?xml version="1.0" encoding="utf-8"?><d:propfind xmlns:d="DAV:"><d:prop><d:displayname /></d:prop></d:propfind>"#)
            .send()
            .await
            .map_err(|e| e.to_string())?;

        match response.status() {
            StatusCode::OK | StatusCode::MULTI_STATUS => {
                let xml = response.text().await.map_err(|e| e.to_string())?;
                Ok(extract_account_paths_from_propfind(
                    &xml,
                    &self.root_url_path(),
                    game,
                ))
            }
            StatusCode::NOT_FOUND => Ok(Vec::new()),
            status => Err(format!("扫描 {} 目录失败: {}", accounts_dir, status)),
        }
    }
}

fn collection_paths_for_structure(base_path: &str, game: &str) -> Vec<String> {
    let mut paths = Vec::new();
    let mut current = String::new();
    for segment in base_path
        .trim_start_matches('/')
        .split('/')
        .filter(|item| !item.is_empty())
    {
        current.push('/');
        current.push_str(segment);
        paths.push(current.clone());
    }
    for segment in game_accounts_dir_relative_path(game)
        .trim_matches('/')
        .split('/')
        .filter(|item| !item.is_empty())
    {
        current.push('/');
        current.push_str(segment);
        paths.push(current.clone());
    }
    paths
}

fn extract_account_paths_from_propfind(xml: &str, root_path: &str, game: &str) -> Vec<String> {
    let trimmed_root = root_path.trim_end_matches('/');
    let base_prefix = format!("{}/", trimmed_root);
    let mut paths = BTreeSet::new();

    for href in extract_href_values(xml) {
        let path = href_to_path(&href);
        if !path.starts_with(&base_prefix) {
            continue;
        }
        let relative = path[base_prefix.len()..]
            .trim()
            .trim_start_matches('/')
            .to_string();
        if is_game_account_path(game, &relative) {
            paths.insert(relative);
        }
    }

    paths.into_iter().collect()
}

fn href_to_path(href: &str) -> String {
    if href.starts_with("http://") || href.starts_with("https://") {
        if let Ok(url) = reqwest::Url::parse(href) {
            return url.path().trim_end_matches('/').to_string();
        }
    }
    href.trim().trim_end_matches('/').to_string()
}

fn extract_href_values(xml: &str) -> Vec<String> {
    let lower = xml.to_ascii_lowercase();
    let mut result = Vec::new();
    let mut cursor = 0usize;

    while let Some(tag_start_rel) = lower[cursor..].find('<') {
        let tag_start = cursor + tag_start_rel;
        let Some(tag_end_rel) = lower[tag_start..].find('>') else {
            break;
        };
        let tag_end = tag_start + tag_end_rel;
        let tag_content = lower[tag_start + 1..tag_end].trim();
        let tag_name = tag_content
            .trim_start_matches('/')
            .split_whitespace()
            .next()
            .unwrap_or("")
            .split(':')
            .last()
            .unwrap_or("");

        if tag_content.starts_with('/') || tag_name != "href" {
            cursor = tag_end + 1;
            continue;
        }

        let content_start = tag_end + 1;
        let Some(close_start_rel) = lower[content_start..].find("</") else {
            break;
        };
        let close_start = content_start + close_start_rel;
        let Some(close_end_rel) = lower[close_start..].find('>') else {
            break;
        };
        let close_end = close_start + close_end_rel;
        let close_content = lower[close_start + 2..close_end].trim();
        let close_name = close_content
            .split_whitespace()
            .next()
            .unwrap_or("")
            .split(':')
            .last()
            .unwrap_or("");
        if close_name == "href" {
            result.push(xml[content_start..close_start].trim().to_string());
        }
        cursor = close_end + 1;
    }

    result
}

async fn scan_remote_bundles(
    client: &WebDavClient,
    game: &str,
) -> Result<Vec<AccountBundle>, String> {
    let mut bundles = Vec::new();
    for path in client.scan_account_paths(game).await? {
        let Some(text) = client.get_text_relative(&path).await? else {
            continue;
        };
        if let Ok(bundle) = parse_bundle_text(&text) {
            bundles.push(bundle);
        }
    }
    Ok(bundles)
}

async fn update_manifest_with_bundle(
    client: &WebDavClient,
    game: &str,
    bundle: &AccountBundle,
) -> Result<Option<String>, String> {
    let manifest_path = game_manifest_relative_path(game);
    let mut warning = None;

    for attempt in 0..=MAX_CONCURRENT_PUT_RETRIES {
        let state = client.load_manifest_state(game).await?;
        let (mut manifest, etag, existed) = match state {
            ManifestLoadState::Existing(manifest, etag) => (manifest, etag, true),
            ManifestLoadState::Missing => {
                let bundles = scan_remote_bundles(client, game).await?;
                if bundles.is_empty() {
                    (default_manifest(), None, false)
                } else {
                    warning = Some("manifest.json 缺失，已按账号文件重建".into());
                    (build_manifest_from_bundles(game, &bundles)?, None, false)
                }
            }
            ManifestLoadState::Invalid(etag) => {
                let bundles = scan_remote_bundles(client, game).await?;
                warning = Some("manifest.json 损坏，已按账号文件重建".into());
                let rebuilt = if bundles.is_empty() {
                    default_manifest()
                } else {
                    build_manifest_from_bundles(game, &bundles)?
                };
                (rebuilt, etag, true)
            }
        };

        manifest.schema_version = 1;
        manifest
            .accounts
            .insert(bundle.account.key.clone(), build_manifest_entry(game, bundle)?);

        let condition = if !existed {
            PutCondition::IfNoneMatchStar
        } else if let Some(ref tag) = etag {
            PutCondition::IfMatch(tag.as_str())
        } else {
            PutCondition::Unconditional
        };

        match client
            .put_json_relative_conditional(&manifest_path, &manifest, condition)
            .await?
        {
            PutOutcome::Written => return Ok(warning),
            PutOutcome::PreconditionFailed => {
                if attempt >= MAX_CONCURRENT_PUT_RETRIES {
                    return Err("更新 manifest.json 时多次发生并发冲突".into());
                }
            }
        }
    }

    Err("更新 manifest.json 时多次发生并发冲突".into())
}

fn extract_webdav_config(config: &AppConfigData) -> Result<WebDavConfigData, String> {
    let mut result = config.webdav.clone();
    result.base_url = normalize_string(&result.base_url);
    result.username = normalize_string(&result.username);
    result.base_path = normalize_base_path(&result.base_path);

    if result.base_url.is_empty()
        || result.username.is_empty()
        || result.password.is_empty()
        || result.base_path.is_empty()
    {
        return Err("请先填写完整的 WebDAV 配置".into());
    }
    Ok(result)
}

async fn test_connection_with_store(store: &LocalStore) -> Result<Value, String> {
    let config = load_config_data(store)?;
    let webdav = extract_webdav_config(&config)?;
    let client = WebDavClient::new(&webdav)?;
    client.ensure_structure(GAME_NAMESPACE).await?;

    let manifest_path = game_manifest_relative_path(GAME_NAMESPACE);
    for attempt in 0..=MAX_CONCURRENT_PUT_RETRIES {
        let (manifest, condition_etag, existed) = match client.load_manifest_state(GAME_NAMESPACE).await? {
            ManifestLoadState::Existing(manifest, etag) => (manifest, etag, true),
            ManifestLoadState::Missing => (default_manifest(), None, false),
            ManifestLoadState::Invalid(_) => {
                return Err("远端 manifest.json 结构错误，请先修复后再重试".into())
            }
        };

        let condition = if !existed {
            PutCondition::IfNoneMatchStar
        } else if let Some(ref tag) = condition_etag {
            PutCondition::IfMatch(tag.as_str())
        } else {
            PutCondition::Unconditional
        };

        match client
            .put_json_relative_conditional(&manifest_path, &manifest, condition)
            .await?
        {
            PutOutcome::Written => break,
            PutOutcome::PreconditionFailed => {
                if attempt >= MAX_CONCURRENT_PUT_RETRIES {
                    return Err("测试连接时 manifest.json 多次发生并发冲突".into());
                }
            }
        }
    }

    match client.load_manifest_state(GAME_NAMESPACE).await? {
        ManifestLoadState::Existing(_, _) => Ok(json!({ "ok": true })),
        _ => Err("manifest.json 写入后无法再次读取".into()),
    }
}

#[command]
pub async fn webdav_test_connection() -> Result<Value, String> {
    test_connection_with_store(&LocalStore::default_app()).await
}

async fn sync_account_with_store(
    store: &LocalStore,
    user_key: Option<String>,
) -> Result<WebDavSyncResult, String> {
    let mut config = load_config_data(store)?;
    let webdav = extract_webdav_config(&config)?;
    let client = WebDavClient::new(&webdav)?;
    client.ensure_structure(GAME_NAMESPACE).await?;

    let target_key = normalize_string(user_key.as_deref().unwrap_or(&config.current_user));
    if target_key.is_empty() || target_key == "none" {
        return Err("请先选择一个账号".into());
    }

    let user = config
        .users
        .iter()
        .find(|item| get_user_key(item) == target_key)
        .cloned()
        .ok_or_else(|| "当前账号不存在，无法执行 WebDAV 同步".to_string())?;

    let local_bundle = build_local_bundle(store, &user)?;
    let local_hash = bundle_hash(&local_bundle)?;
    let state = config
        .webdav_state
        .get(&target_key)
        .cloned()
        .unwrap_or_default();
    let has_previous_state = config.webdav_state.contains_key(&target_key);

    for attempt in 0..=MAX_CONCURRENT_PUT_RETRIES {
        let manifest_state = client.load_manifest_state(GAME_NAMESPACE).await?;
        let manifest = match &manifest_state {
            ManifestLoadState::Existing(manifest, _) => Some(manifest),
            _ => None,
        };

        let remote_payload = client
            .download_account_for_key(GAME_NAMESPACE, &target_key, manifest)
            .await?;
        let remote_etag = remote_payload.as_ref().and_then(|item| item.etag.clone());
        let remote_existed = remote_payload.is_some();

        let remote_bundle = if let Some(payload) = remote_payload.as_ref() {
            match parse_bundle_text(&payload.text) {
                Ok(bundle) => Some(bundle),
                Err(error) => {
                    let remote_value = match serde_json::from_str::<Value>(&payload.text) {
                        Ok(raw) => json!({
                            "parseError": error,
                            "raw": raw,
                        }),
                        Err(_) => json!({
                            "parseError": error,
                            "rawText": payload.text,
                        }),
                    };
                    let _ = save_conflict_snapshots(
                        store,
                        &target_key,
                        &bundle_to_value(&local_bundle),
                        &remote_value,
                    );
                    return Err("检测到账号冲突，已暂停同步：远端账号文件结构损坏".into());
                }
            }
        } else {
            None
        };

        if let Some(remote_bundle) = remote_bundle.as_ref() {
            if let Err(error) = validate_identity(&local_bundle, remote_bundle) {
                let _ = save_conflict_snapshots(
                    store,
                    &target_key,
                    &bundle_to_value(&local_bundle),
                    &bundle_to_value(remote_bundle),
                );
                return Err(format!("存在账号冲突，已暂停同步：{}", error));
            }
            if let Err(error) = validate_record_conflicts(&local_bundle, remote_bundle) {
                let _ = save_conflict_snapshots(
                    store,
                    &target_key,
                    &bundle_to_value(&local_bundle),
                    &bundle_to_value(remote_bundle),
                );
                return Err(format!("存在账号冲突，已暂停同步：{}", error));
            }
        }

        let remote_hash = if let Some(bundle) = remote_bundle.as_ref() {
            bundle_hash(bundle)?
        } else {
            String::new()
        };

        let decide_without_state = |local_bundle: &AccountBundle,
                                    remote_bundle: Option<&AccountBundle>,
                                    local_hash: &str,
                                    remote_hash: &str| {
            let Some(remote_bundle) = remote_bundle else {
                return "uploaded".to_string();
            };
            if local_hash == remote_hash {
                return "noop".to_string();
            }
            if !bundle_has_records(local_bundle) && bundle_has_records(remote_bundle) {
                return "downloaded".to_string();
            }
            if bundle_has_records(local_bundle) && !bundle_has_records(remote_bundle) {
                return "uploaded".to_string();
            }
            "merged".to_string()
        };

        let mut action = if !has_previous_state {
            decide_without_state(
                &local_bundle,
                remote_bundle.as_ref(),
                &local_hash,
                &remote_hash,
            )
        } else if remote_bundle.is_none() {
            "uploaded".to_string()
        } else if local_hash == state.last_local_hash && remote_hash == state.last_remote_hash {
            "noop".to_string()
        } else if local_hash != state.last_local_hash && remote_hash == state.last_remote_hash {
            "uploaded".to_string()
        } else if local_hash == state.last_local_hash && remote_hash != state.last_remote_hash {
            "downloaded".to_string()
        } else {
            "merged".to_string()
        };

        if let Some(remote_bundle) = remote_bundle.as_ref() {
            if (action == "uploaded" && bundle_has_fields_missing_from(remote_bundle, &local_bundle))
                || (action == "downloaded"
                    && bundle_has_fields_missing_from(&local_bundle, remote_bundle))
            {
                action = "merged".to_string();
            }
        }

        let put_condition = if !remote_existed {
            PutCondition::IfNoneMatchStar
        } else if let Some(ref tag) = remote_etag {
            PutCondition::IfMatch(tag.as_str())
        } else {
            PutCondition::Unconditional
        };

        let mut warning_parts: Vec<String> = Vec::new();
        let now = now_iso_string();
        let mut manifest_updated = false;
        let mut local_changed = false;
        let mut final_bundle = local_bundle.clone();

        let final_hash = match action.as_str() {
            "noop" => {
                config.webdav_state.insert(
                    target_key.clone(),
                    WebDavStateItem {
                        last_local_hash: local_hash.clone(),
                        last_remote_hash: remote_hash.clone(),
                        last_sync_at: if state.last_sync_at.trim().is_empty() {
                            now.clone()
                        } else {
                            state.last_sync_at.clone()
                        },
                    },
                );
                save_config_data(store, &config)?;
                return Ok(WebDavSyncResult {
                    account_key: target_key,
                    status: "noop".into(),
                    message: "双端无变化，未执行写入。".into(),
                    warning: None,
                    local_changed: false,
                    manifest_updated: false,
                    updated_at: now,
                });
            }
            "uploaded" => {
                final_bundle.updated_at = now.clone();
                let outcome = client
                    .put_json_relative_conditional(
                        &account_relative_path(GAME_NAMESPACE, &target_key),
                        &bundle_to_remote_value(&final_bundle),
                        put_condition,
                    )
                    .await?;
                if outcome == PutOutcome::PreconditionFailed {
                    if attempt < MAX_CONCURRENT_PUT_RETRIES {
                        continue;
                    }
                    return Err("检测到多设备并发写入冲突，多次重试后仍未成功，请稍后重试".into());
                }
                write_bundle_to_local_record(store, &target_key, &final_bundle)?;
                match update_manifest_with_bundle(&client, GAME_NAMESPACE, &final_bundle).await {
                    Ok(warning) => {
                        manifest_updated = true;
                        if let Some(warning) = warning {
                            warning_parts.push(warning);
                        }
                    }
                    Err(error) => warning_parts.push(error),
                }
                bundle_hash(&final_bundle)?
            }
            "downloaded" => {
                let remote_bundle = remote_bundle.ok_or_else(|| "远端账号文件不存在".to_string())?;
                write_bundle_to_local_record(store, &target_key, &remote_bundle)?;
                upsert_user_from_bundle(&mut config, &remote_bundle, false)?;
                let hash = bundle_hash(&remote_bundle)?;
                final_bundle = remote_bundle;
                local_changed = true;
                hash
            }
            "merged" => {
                let remote_bundle = remote_bundle.ok_or_else(|| "远端账号文件不存在".to_string())?;
                let merged = match merge_bundles(&local_bundle, &remote_bundle) {
                    Ok(merged) => merged,
                    Err(error) => {
                        let _ = save_conflict_snapshots(
                            store,
                            &target_key,
                            &bundle_to_value(&local_bundle),
                            &bundle_to_value(&remote_bundle),
                        );
                        return Err(format!("检测到账号冲突，已暂停同步：{}", error));
                    }
                };
                let outcome = client
                    .put_json_relative_conditional(
                        &account_relative_path(GAME_NAMESPACE, &target_key),
                        &bundle_to_remote_value(&merged),
                        put_condition,
                    )
                    .await?;
                if outcome == PutOutcome::PreconditionFailed {
                    if attempt < MAX_CONCURRENT_PUT_RETRIES {
                        continue;
                    }
                    return Err("检测到多设备并发写入冲突，多次重试后仍未成功，请稍后重试".into());
                }
                write_bundle_to_local_record(store, &target_key, &merged)?;
                upsert_user_from_bundle(&mut config, &merged, false)?;
                match update_manifest_with_bundle(&client, GAME_NAMESPACE, &merged).await {
                    Ok(warning) => {
                        manifest_updated = true;
                        if let Some(warning) = warning {
                            warning_parts.push(warning);
                        }
                    }
                    Err(error) => warning_parts.push(error),
                }
                let hash = bundle_hash(&merged)?;
                final_bundle = merged;
                local_changed = true;
                hash
            }
            _ => return Err("未知同步状态".into()),
        };

        config.webdav_state.insert(
            target_key.clone(),
            WebDavStateItem {
                last_local_hash: final_hash.clone(),
                last_remote_hash: final_hash.clone(),
                last_sync_at: final_bundle.updated_at.clone(),
            },
        );
        save_config_data(store, &config)?;

        let message = match action.as_str() {
            "uploaded" => "本地账号数据已上传到 WebDAV。".to_string(),
            "downloaded" => "已使用 WebDAV 远端数据覆盖本地账号数据。".to_string(),
            "merged" => "检测到双端变更，已完成自动并集合并。".to_string(),
            _ => "同步完成。".to_string(),
        };

        return Ok(WebDavSyncResult {
            account_key: target_key,
            status: action,
            message,
            warning: if warning_parts.is_empty() {
                None
            } else {
                Some(warning_parts.join("；"))
            },
            local_changed,
            manifest_updated,
            updated_at: final_bundle.updated_at,
        });
    }

    Err("检测到多设备并发写入冲突，多次重试后仍未成功，请稍后重试".into())
}

#[command]
pub async fn webdav_sync_account(user_key: Option<String>) -> Result<WebDavSyncResult, String> {
    sync_account_with_store(&LocalStore::default_app(), user_key).await
}

async fn list_restore_accounts_with_store(
    store: &LocalStore,
) -> Result<Vec<WebDavRestoreAccount>, String> {
    let config = load_config_data(store)?;
    let webdav = extract_webdav_config(&config)?;
    let client = WebDavClient::new(&webdav)?;
    client.ensure_structure(GAME_NAMESPACE).await?;

    let manifest_state = client.load_manifest_state(GAME_NAMESPACE).await?;
    let mut by_key: BTreeMap<String, AccountBundle> = BTreeMap::new();

    let (existing_manifest, manifest_etag) = match &manifest_state {
        ManifestLoadState::Existing(manifest, etag) => (Some(manifest), etag.clone()),
        ManifestLoadState::Invalid(etag) => (None, etag.clone()),
        ManifestLoadState::Missing => (None, None),
    };

    if let Some(manifest) = existing_manifest {
        for key in manifest.accounts.keys() {
            let Some(downloaded) = client
                .download_account_for_key(GAME_NAMESPACE, key, Some(manifest))
                .await?
            else {
                continue;
            };
            if let Ok(bundle) = parse_bundle_text(&downloaded.text) {
                by_key.insert(bundle.account.key.clone(), bundle);
            }
        }
    }

    for bundle in scan_remote_bundles(&client, GAME_NAMESPACE).await? {
        by_key.insert(bundle.account.key.clone(), bundle);
    }

    let bundles: Vec<_> = by_key.into_values().collect();
    if !bundles.is_empty() {
        let rebuilt = build_manifest_from_bundles(GAME_NAMESPACE, &bundles)?;
        let needs_rewrite = match existing_manifest {
            None => true,
            Some(existing) => {
                existing.accounts.len() != rebuilt.accounts.len()
                    || existing.accounts.iter().any(|(k, v)| {
                        rebuilt
                            .accounts
                            .get(k)
                            .map(|rv| rv.path != v.path || rv.content_hash != v.content_hash)
                            .unwrap_or(true)
                    })
            }
        };
        if needs_rewrite {
            let condition = match (&manifest_state, manifest_etag.as_deref()) {
                (ManifestLoadState::Missing, _) => PutCondition::IfNoneMatchStar,
                (_, Some(tag)) => PutCondition::IfMatch(tag),
                _ => PutCondition::Unconditional,
            };
            let _ = client
                .put_json_relative_conditional(
                    &game_manifest_relative_path(GAME_NAMESPACE),
                    &rebuilt,
                    condition,
                )
                .await;
        }
    }

    let mut result = bundles
        .into_iter()
        .map(|bundle| WebDavRestoreAccount {
            key: bundle.account.key,
            provider: bundle.account.provider,
            uid: bundle.account.uid,
            role_id: bundle.account.role_id,
            updated_at: bundle.updated_at,
        })
        .collect::<Vec<_>>();
    result.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    Ok(result)
}

#[command]
pub async fn webdav_list_restore_accounts() -> Result<Vec<WebDavRestoreAccount>, String> {
    list_restore_accounts_with_store(&LocalStore::default_app()).await
}

async fn restore_accounts_with_store(
    store: &LocalStore,
    keys: Vec<String>,
) -> Result<WebDavRestoreResult, String> {
    let selected_keys = keys
        .into_iter()
        .map(|item| normalize_string(&item))
        .filter(|item| !item.is_empty())
        .collect::<Vec<_>>();
    if selected_keys.is_empty() {
        return Err("请至少选择一个远端账号".into());
    }

    let mut config = load_config_data(store)?;
    let webdav = extract_webdav_config(&config)?;
    let client = WebDavClient::new(&webdav)?;
    client.ensure_structure(GAME_NAMESPACE).await?;

    let manifest_state = client.load_manifest_state(GAME_NAMESPACE).await?;
    let manifest = match &manifest_state {
        ManifestLoadState::Existing(manifest, _) => Some(manifest),
        _ => None,
    };

    let mut restored = Vec::new();

    for key in selected_keys {
        let Some(downloaded) = client
            .download_account_for_key(GAME_NAMESPACE, &key, manifest)
            .await?
        else {
            return Err(format!("远端账号文件不存在：{}", key));
        };
        let bundle =
            parse_bundle_text(&downloaded.text).map_err(|_| format!("远端账号文件损坏：{}", key))?;
        write_bundle_to_local_record(store, &bundle.account.key, &bundle)?;
        upsert_user_from_bundle(&mut config, &bundle, true)?;
        let hash = bundle_hash(&bundle)?;
        config.webdav_state.insert(
            bundle.account.key.clone(),
            WebDavStateItem {
                last_local_hash: hash.clone(),
                last_remote_hash: hash.clone(),
                last_sync_at: bundle.updated_at.clone(),
            },
        );
        restored.push(bundle.account.key.clone());
    }

    if !restored.is_empty() {
        let has_current_user = config
            .users
            .iter()
            .any(|user| get_user_key(user) == config.current_user);
        if !has_current_user {
            config.current_user = restored[0].clone();
        }
    }

    save_config_data(store, &config)?;
    Ok(WebDavRestoreResult {
        restored,
        current_user: config.current_user,
    })
}

#[command]
pub async fn webdav_restore_accounts(keys: Vec<String>) -> Result<WebDavRestoreResult, String> {
    restore_accounts_with_store(&LocalStore::default_app(), keys).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_app_config_preserves_metadata_extra_fields() {
        let input = json!({
            "users": [],
            "currentUser": "none",
            "theme": "dark",
            "metadata": {
                "mode": "manual",
                "selectedSourceId": "custom-s3",
                "customSources": [
                    {
                        "id": "custom-s3",
                        "name": "My S3",
                        "baseUrl": "https://s3.example.com/bucket/prefix",
                        "enabled": true
                    }
                ]
            }
        });
        let parsed: AppConfigData = serde_json::from_value(input).unwrap();
        let output = serde_json::to_value(&parsed).unwrap();
        assert_eq!(output["metadata"]["mode"], "manual");
        assert_eq!(
            output["metadata"]["customSources"][0]["baseUrl"],
            "https://s3.example.com/bucket/prefix"
        );
    }

    #[test]
    fn test_game_scoped_webdav_paths_and_isolation() {
        assert_eq!(
            game_manifest_relative_path("arknights"),
            "arknights/manifest.json"
        );
        assert_eq!(
            game_accounts_dir_relative_path("arknights"),
            "arknights/accounts"
        );
        assert_eq!(
            account_relative_path("arknights", "2000001"),
            "arknights/accounts/2000001.json"
        );
        assert_eq!(
            game_manifest_relative_path("endfield"),
            "endfield/manifest.json"
        );
        assert_eq!(
            account_relative_path("endfield", "2000001"),
            "endfield/accounts/2000001.json"
        );

        assert!(is_game_account_path(
            "arknights",
            "arknights/accounts/2000001.json"
        ));
        assert!(!is_game_account_path(
            "arknights",
            "endfield/accounts/2000001.json"
        ));
        assert!(!is_game_account_path(
            "arknights",
            "arknights/manifest.json"
        ));
        assert!(!is_game_account_path(
            "arknights",
            "arknights/accounts/nested/2000001.json"
        ));
        assert!(!is_game_account_path("arknights", "arknights/accounts/"));
    }

    #[test]
    fn test_collection_paths_for_structure() {
        assert_eq!(
            collection_paths_for_structure("/arkcat", "arknights"),
            vec!["/arkcat", "/arkcat/arknights", "/arkcat/arknights/accounts"]
        );
        assert_eq!(
            collection_paths_for_structure("/sync/arkcat", "endfield"),
            vec![
                "/sync",
                "/sync/arkcat",
                "/sync/arkcat/endfield",
                "/sync/arkcat/endfield/accounts"
            ]
        );
    }

    #[test]
    fn test_extract_account_paths_from_propfind_handles_base_url_prefix_and_isolates_games() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
        <d:multistatus xmlns:d="DAV:">
          <d:response><d:href>/dav/arkcat/arknights/accounts/</d:href></d:response>
          <d:response><d:href>/dav/arkcat/arknights/manifest.json</d:href></d:response>
          <d:response><d:href>/dav/arkcat/arknights/accounts/2000001.json</d:href></d:response>
          <d:response><d:href>https://dav.jianguoyun.com/dav/arkcat/arknights/accounts/123456_789.json</d:href></d:response>
          <d:response><d:href>/dav/arkcat/endfield/accounts/2000001.json</d:href></d:response>
        </d:multistatus>"#;

        let ak_paths = extract_account_paths_from_propfind(xml, "/dav/arkcat", "arknights");
        assert_eq!(
            ak_paths,
            vec![
                "arknights/accounts/123456_789.json",
                "arknights/accounts/2000001.json"
            ]
        );

        let ef_paths = extract_account_paths_from_propfind(xml, "/dav/arkcat", "endfield");
        assert_eq!(ef_paths, vec!["endfield/accounts/2000001.json"]);
    }

    #[test]
    fn test_webdav_client_root_url_path() {
        let client_with_prefix = WebDavClient::new(&WebDavConfigData {
            base_url: "https://dav.jianguoyun.com/dav/".into(),
            username: "u".into(),
            password: "p".into(),
            base_path: "/arkcat".into(),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(client_with_prefix.root_url_path(), "/dav/arkcat");

        let client_root = WebDavClient::new(&WebDavConfigData {
            base_url: "https://webdav.example.com".into(),
            username: "u".into(),
            password: "p".into(),
            base_path: "/arkcat".into(),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(client_root.root_url_path(), "/arkcat");
    }

    // ==================== 内置 Mock WebDAV 服务端与多设备集成测试 ====================

    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering as AtomicOrdering};
    use std::sync::{Arc, Mutex};
    use std::thread;

    struct MockFile {
        body: Vec<u8>,
        etag: String,
    }

    type BeforePutHook = Box<dyn FnMut(&str, &mut MockWebDavState) -> bool + Send>;

    struct MockWebDavState {
        collections: BTreeSet<String>,
        files: HashMap<String, MockFile>,
        version: u64,
        precondition_failures: usize,
        conflict_409_count: usize,
        before_put_hook: Option<BeforePutHook>,
    }

    impl MockWebDavState {
        fn new(mount_prefix: &str) -> Self {
            let mut collections = BTreeSet::new();
            collections.insert("/".to_string());
            let mut cur = String::new();
            for seg in mount_prefix.trim_matches('/').split('/').filter(|s| !s.is_empty()) {
                cur.push('/');
                cur.push_str(seg);
                collections.insert(cur.clone());
            }
            Self {
                collections,
                files: HashMap::new(),
                version: 0,
                precondition_failures: 0,
                conflict_409_count: 0,
                before_put_hook: None,
            }
        }

        fn next_etag(&mut self) -> String {
            self.version += 1;
            format!("\"v{}\"", self.version)
        }

        fn seed_file(&mut self, full_path: &str, body: Vec<u8>) -> String {
            let norm = normalize_mock_path(full_path);
            let mut cur = String::new();
            if let Some((parent, _)) = norm.rsplit_once('/') {
                for seg in parent.trim_matches('/').split('/').filter(|s| !s.is_empty()) {
                    cur.push('/');
                    cur.push_str(seg);
                    self.collections.insert(cur.clone());
                }
            }
            let etag = self.next_etag();
            self.files.insert(
                norm,
                MockFile {
                    body,
                    etag: etag.clone(),
                },
            );
            etag
        }
    }

    fn normalize_mock_path(raw: &str) -> String {
        let stripped = raw.split('?').next().unwrap_or(raw).trim();
        if stripped.is_empty() || stripped == "/" {
            return "/".to_string();
        }
        let mut s = stripped.trim_end_matches('/').to_string();
        if !s.starts_with('/') {
            s.insert(0, '/');
        }
        s
    }

    fn parent_mock_path(path: &str) -> String {
        let norm = normalize_mock_path(path);
        if norm == "/" {
            return "/".to_string();
        }
        match norm.rsplit_once('/') {
            Some(("", _)) | None => "/".to_string(),
            Some((parent, _)) => parent.to_string(),
        }
    }

    struct MockWebDavServer {
        addr: String,
        mount_prefix: String,
        state: Arc<Mutex<MockWebDavState>>,
        shutdown: Arc<AtomicBool>,
        handle: Option<thread::JoinHandle<()>>,
    }

    impl MockWebDavServer {
        fn start(mount_prefix: &str) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock webdav");
            listener
                .set_nonblocking(true)
                .expect("set_nonblocking mock webdav");
            let addr = format!("http://{}", listener.local_addr().unwrap());
            let state = Arc::new(Mutex::new(MockWebDavState::new(mount_prefix)));
            let shutdown = Arc::new(AtomicBool::new(false));

            let state_clone = Arc::clone(&state);
            let shutdown_clone = Arc::clone(&shutdown);
            let handle = thread::spawn(move || {
                while !shutdown_clone.load(AtomicOrdering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            let st = Arc::clone(&state_clone);
                            let _ = stream.set_nonblocking(false);
                            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                            let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
                            handle_mock_http(stream, st);
                        }
                        Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(5));
                        }
                        Err(_) => break,
                    }
                }
            });

            Self {
                addr,
                mount_prefix: mount_prefix.trim_end_matches('/').to_string(),
                state,
                shutdown,
                handle: Some(handle),
            }
        }

        fn base_url(&self) -> String {
            format!("{}{}", self.addr, self.mount_prefix)
        }

        fn full_path(&self, rel: &str) -> String {
            let rel = rel.trim_start_matches('/');
            if self.mount_prefix.is_empty() {
                format!("/{}", rel)
            } else {
                format!("{}/{}", self.mount_prefix, rel)
            }
        }
    }

    impl Drop for MockWebDavServer {
        fn drop(&mut self) {
            self.shutdown.store(true, AtomicOrdering::Relaxed);
            if let Some(handle) = self.handle.take() {
                let _ = handle.join();
            }
        }
    }

    fn write_mock_response(
        stream: &mut TcpStream,
        status: &str,
        extra_headers: &[(&str, &str)],
        body: &[u8],
    ) {
        let mut head = format!(
            "HTTP/1.1 {}\r\nContent-Length: {}\r\nConnection: close\r\n",
            status,
            body.len()
        );
        for (k, v) in extra_headers {
            head.push_str(&format!("{}: {}\r\n", k, v));
        }
        head.push_str("\r\n");
        let _ = stream.write_all(head.as_bytes());
        let _ = stream.write_all(body);
        let _ = stream.flush();
    }

    fn handle_mock_http(mut stream: TcpStream, state: Arc<Mutex<MockWebDavState>>) {
        let mut reader = BufReader::new(stream.try_clone().expect("clone tcp stream"));
        let mut request_line = String::new();
        if reader.read_line(&mut request_line).unwrap_or(0) == 0 {
            return;
        }
        let mut parts = request_line.trim().split_whitespace();
        let method = parts.next().unwrap_or("").to_string();
        let target = parts.next().unwrap_or("/").to_string();

        let mut headers: HashMap<String, String> = HashMap::new();
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap_or(0) == 0 {
                break;
            }
            let trimmed = line.trim_end_matches(&['\r', '\n'][..]);
            if trimmed.is_empty() {
                break;
            }
            if let Some((k, v)) = trimmed.split_once(':') {
                headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
            }
        }

        let content_len: usize = headers
            .get("content-length")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        let mut body = vec![0u8; content_len];
        if content_len > 0 && reader.read_exact(&mut body).is_err() {
            return;
        }

        if !headers
            .get("authorization")
            .map(|v| v.starts_with("Basic "))
            .unwrap_or(false)
        {
            write_mock_response(&mut stream, "401 Unauthorized", &[], b"unauthorized");
            return;
        }

        let path = normalize_mock_path(&target);
        let mut guard = state.lock().unwrap();

        match method.as_str() {
            "PROPFIND" => {
                let depth = headers.get("depth").map(|s| s.as_str()).unwrap_or("0");
                let is_col = guard.collections.contains(&path);
                let is_file = guard.files.contains_key(&path);
                if !is_col && !is_file {
                    write_mock_response(&mut stream, "404 Not Found", &[], b"");
                    return;
                }
                let mut hrefs = Vec::new();
                hrefs.push(if is_col && path != "/" {
                    format!("{}/", path)
                } else {
                    path.clone()
                });
                if is_col && depth == "1" {
                    let prefix = if path == "/" {
                        "/".to_string()
                    } else {
                        format!("{}/", path)
                    };
                    for col in &guard.collections {
                        if col != &path && col.starts_with(&prefix) {
                            let rest = &col[prefix.len()..];
                            if !rest.contains('/') {
                                hrefs.push(format!("{}/", col));
                            }
                        }
                    }
                    let mut child_files: Vec<String> = guard
                        .files
                        .keys()
                        .filter(|f| f.starts_with(&prefix) && !f[prefix.len()..].contains('/'))
                        .cloned()
                        .collect();
                    child_files.sort();
                    hrefs.extend(child_files);
                }
                let mut xml = String::from(
                    r#"<?xml version="1.0" encoding="utf-8"?><d:multistatus xmlns:d="DAV:">"#,
                );
                for href in hrefs {
                    xml.push_str(&format!("<d:response><d:href>{}</d:href></d:response>", href));
                }
                xml.push_str("</d:multistatus>");
                write_mock_response(
                    &mut stream,
                    "207 Multi-Status",
                    &[("Content-Type", "application/xml; charset=utf-8")],
                    xml.as_bytes(),
                );
            }
            "MKCOL" => {
                if guard.collections.contains(&path) || guard.files.contains_key(&path) {
                    write_mock_response(&mut stream, "405 Method Not Allowed", &[], b"");
                    return;
                }
                let parent = parent_mock_path(&path);
                if !guard.collections.contains(&parent) {
                    guard.conflict_409_count += 1;
                    write_mock_response(&mut stream, "409 Conflict", &[], b"missing parent");
                    return;
                }
                guard.collections.insert(path);
                write_mock_response(&mut stream, "201 Created", &[], b"");
            }
            "GET" => {
                if let Some(file) = guard.files.get(&path) {
                    let etag = file.etag.clone();
                    let bytes = file.body.clone();
                    write_mock_response(
                        &mut stream,
                        "200 OK",
                        &[
                            ("Content-Type", "application/json; charset=utf-8"),
                            ("ETag", etag.as_str()),
                        ],
                        &bytes,
                    );
                } else {
                    write_mock_response(&mut stream, "404 Not Found", &[], b"");
                }
            }
            "PUT" => {
                let parent = parent_mock_path(&path);
                if !guard.collections.contains(&parent) {
                    guard.conflict_409_count += 1;
                    write_mock_response(&mut stream, "409 Conflict", &[], b"missing parent");
                    return;
                }

                if let Some(mut hook) = guard.before_put_hook.take() {
                    let consumed = hook(&path, &mut guard);
                    if !consumed && guard.before_put_hook.is_none() {
                        guard.before_put_hook = Some(hook);
                    }
                }

                let existing_etag = guard.files.get(&path).map(|f| f.etag.clone());
                if let Some(if_none_match) = headers.get("if-none-match") {
                    if if_none_match.trim() == "*" && existing_etag.is_some() {
                        guard.precondition_failures += 1;
                        write_mock_response(&mut stream, "412 Precondition Failed", &[], b"");
                        return;
                    }
                }
                if let Some(if_match) = headers.get("if-match") {
                    if existing_etag.as_deref() != Some(if_match.trim()) {
                        guard.precondition_failures += 1;
                        write_mock_response(&mut stream, "412 Precondition Failed", &[], b"");
                        return;
                    }
                }

                let existed = existing_etag.is_some();
                let new_etag = guard.next_etag();
                guard.files.insert(
                    path,
                    MockFile {
                        body,
                        etag: new_etag.clone(),
                    },
                );
                let status = if existed {
                    "204 No Content"
                } else {
                    "201 Created"
                };
                write_mock_response(&mut stream, status, &[("ETag", new_etag.as_str())], b"");
            }
            _ => {
                write_mock_response(&mut stream, "405 Method Not Allowed", &[], b"");
            }
        }
    }

    static TEST_DIR_SEQ: AtomicUsize = AtomicUsize::new(0);

    struct TempDevice {
        root: PathBuf,
        store: LocalStore,
    }

    impl TempDevice {
        fn new(label: &str) -> Self {
            let seq = TEST_DIR_SEQ.fetch_add(1, AtomicOrdering::Relaxed);
            let root = std::env::temp_dir().join(format!(
                "arkcat_webdav_test_{}_{}_{}",
                label,
                std::process::id(),
                seq
            ));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root).unwrap();
            let store = LocalStore::from_root(root.clone());
            Self { root, store }
        }

        fn write_config(&self, config: &Value) {
            let path = self.store.config_path().unwrap();
            fs::write(path, serde_json::to_string_pretty(config).unwrap()).unwrap();
        }

        fn read_config_json(&self) -> Value {
            let content = fs::read_to_string(self.store.config_path().unwrap()).unwrap();
            serde_json::from_str(&content).unwrap()
        }

        fn write_records(&self, user_key: &str, records: Value) {
            let path = self.store.record_path(user_key).unwrap();
            let payload = json!({
                "updatedAt": now_iso_string(),
                "records": records,
            });
            fs::write(path, serde_json::to_string_pretty(&payload).unwrap()).unwrap();
        }

        fn read_records_map(&self, user_key: &str) -> Map<String, Value> {
            let content = fs::read_to_string(self.store.record_path(user_key).unwrap()).unwrap();
            let parsed: Value = serde_json::from_str(&content).unwrap();
            parsed
                .get("records")
                .and_then(|v| v.as_object())
                .cloned()
                .unwrap_or_default()
        }
    }

    impl Drop for TempDevice {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn sample_user_json(uid: &str, nick: &str) -> Value {
        json!({
            "key": uid,
            "uid": uid,
            "token": "tok_secret",
            "provider": "hypergryph",
            "channelName": "官服",
            "isOfficial": true,
            "source": "login",
            "roleId": {
                "serverId": "1",
                "serverName": "官服",
                "nickName": nick,
                "roleId": uid
            }
        })
    }

    fn sample_config_json(base_url: &str, base_path: &str, users: Vec<Value>, current: &str) -> Value {
        json!({
            "users": users,
            "currentUser": current,
            "theme": "dark",
            "webdav": {
                "baseUrl": base_url,
                "username": "tester",
                "password": "secret",
                "basePath": base_path,
                "autoSync": false,
                "silentAutoSync": true
            },
            "webdavState": {}
        })
    }

    fn sample_pull(
        pool_id: Option<&str>,
        char_id: Option<&str>,
        char_name: &str,
        rarity: i64,
        gacha_ts: i64,
        pos: i64,
        source: &str,
        category: Option<&str>,
    ) -> (String, Value) {
        let ts_sec = gacha_ts / 1000;
        let key = if source == "legacy" {
            format!("legacy:{}:{}", ts_sec, pos)
        } else {
            format!(
                "{}:{}:{}:{}",
                pool_id.unwrap_or("unknown"),
                char_id.unwrap_or("unknown"),
                gacha_ts,
                pos
            )
        };
        let mut obj = Map::new();
        obj.insert("key".into(), json!(key));
        obj.insert("poolId".into(), json!(pool_id));
        obj.insert("poolName".into(), json!("限定寻访"));
        if let Some(cat) = category {
            obj.insert("category".into(), json!(cat));
        }
        obj.insert("charId".into(), json!(char_id));
        obj.insert("charName".into(), json!(char_name));
        obj.insert("rarity".into(), json!(rarity));
        obj.insert("isNew".into(), json!(false));
        obj.insert("gachaTs".into(), json!(gacha_ts));
        obj.insert("tsSec".into(), json!(ts_sec));
        obj.insert("pos".into(), json!(pos));
        obj.insert("source".into(), json!(source));
        (key, Value::Object(obj))
    }

    #[tokio::test]
    async fn test_e2e_empty_account_sync_and_preserves_user_extra_fields() {
        let server = MockWebDavServer::start("/dav");
        let dev = TempDevice::new("empty_account");
        dev.write_config(&sample_config_json(
            &server.base_url(),
            "/arkcat",
            vec![sample_user_json("2000001", "博士#0001")],
            "2000001",
        ));

        let test_res = test_connection_with_store(&dev.store).await.unwrap();
        assert_eq!(test_res["ok"], true);

        let sync_res = sync_account_with_store(&dev.store, Some("2000001".into()))
            .await
            .unwrap();
        assert_eq!(sync_res.status, "uploaded");
        assert!(sync_res.manifest_updated);

        // 二次同步应为 noop
        let noop_res = sync_account_with_store(&dev.store, Some("2000001".into()))
            .await
            .unwrap();
        assert_eq!(noop_res.status, "noop");

        // AppUser 扩展字段（channelName / isOfficial）不得被抹掉
        let cfg = dev.read_config_json();
        assert_eq!(cfg["users"][0]["channelName"], "官服");
        assert_eq!(cfg["users"][0]["isOfficial"], true);

        // 远端应无 409 且路径落在 /dav/arkcat/arknights/ 下
        let guard = server.state.lock().unwrap();
        assert_eq!(guard.conflict_409_count, 0);
        assert!(guard
            .files
            .contains_key("/dav/arkcat/arknights/accounts/2000001.json"));
        assert!(guard
            .files
            .contains_key("/dav/arkcat/arknights/manifest.json"));
    }

    #[tokio::test]
    async fn test_e2e_two_devices_restore_and_diverged_offline_merge() {
        let server = MockWebDavServer::start("/dav");
        let dev_a = TempDevice::new("diverge_a");
        let dev_b = TempDevice::new("diverge_b");

        let (k1, p1) = sample_pull(
            Some("NORM_1"),
            Some("char_1035_wisdel"),
            "维什戴尔",
            5,
            1_700_000_001_000,
            0,
            "api",
            Some("norm"),
        );
        let (k2, p2) = sample_pull(
            Some("NORM_1"),
            Some("char_1012_skadi2"),
            "浊心斯卡蒂",
            5,
            1_700_000_100_000,
            0,
            "api",
            Some("norm"),
        );
        let (k3, p3) = sample_pull(
            Some("NORM_1"),
            Some("char_002_amiya"),
            "阿米娅",
            4,
            1_700_000_200_000,
            0,
            "api",
            Some("norm"),
        );

        // 1. 设备 A 初始同步 P1
        dev_a.write_config(&sample_config_json(
            &server.base_url(),
            "/arkcat",
            vec![sample_user_json("2000001", "博士#0001")],
            "2000001",
        ));
        dev_a.write_records("2000001", json!({ &k1: p1 }));
        assert_eq!(
            sync_account_with_store(&dev_a.store, Some("2000001".into()))
                .await
                .unwrap()
                .status,
            "uploaded"
        );

        // 2. 设备 B 作为全新设备扫描并恢复账号
        dev_b.write_config(&sample_config_json(
            &server.base_url(),
            "/arkcat",
            vec![],
            "none",
        ));
        let remote_list = list_restore_accounts_with_store(&dev_b.store)
            .await
            .unwrap();
        assert_eq!(remote_list.len(), 1);
        assert_eq!(remote_list[0].key, "2000001");

        let restore_res = restore_accounts_with_store(&dev_b.store, vec!["2000001".into()])
            .await
            .unwrap();
        assert_eq!(restore_res.restored, vec!["2000001"]);
        assert_eq!(dev_b.read_records_map("2000001").len(), 1);

        // 3. 双端离线分叉：A 新增 P2，B 新增 P3
        dev_a.write_records("2000001", json!({ &k1: p1, &k2: p2 }));
        dev_b.write_records("2000001", json!({ &k1: p1, &k3: p3 }));

        // A 先上传
        assert_eq!(
            sync_account_with_store(&dev_a.store, Some("2000001".into()))
                .await
                .unwrap()
                .status,
            "uploaded"
        );

        // B 再同步，自动触发双端并集合并
        let merge_res = sync_account_with_store(&dev_b.store, Some("2000001".into()))
            .await
            .unwrap();
        assert_eq!(merge_res.status, "merged");
        assert!(merge_res.local_changed);

        let b_records = dev_b.read_records_map("2000001");
        assert_eq!(b_records.len(), 3);
        assert!(b_records.contains_key(&k1));
        assert!(b_records.contains_key(&k2));
        assert!(b_records.contains_key(&k3));

        // 4. A 再次同步拉取完整合并结果，随后双端收敛到 noop
        let a_pull_res = sync_account_with_store(&dev_a.store, Some("2000001".into()))
            .await
            .unwrap();
        assert_eq!(a_pull_res.status, "downloaded");
        let a_records = dev_a.read_records_map("2000001");
        assert_eq!(a_records.len(), 3);
        assert!(a_records.contains_key(&k3));

        assert_eq!(
            sync_account_with_store(&dev_a.store, Some("2000001".into()))
                .await
                .unwrap()
                .status,
            "noop"
        );
        assert_eq!(
            sync_account_with_store(&dev_b.store, Some("2000001".into()))
                .await
                .unwrap()
                .status,
            "noop"
        );
    }

    #[tokio::test]
    async fn test_e2e_two_devices_legacy_and_api_dedup_plus_import_upgrade() {
        let server = MockWebDavServer::start("");
        let dev_a = TempDevice::new("legacy_a");
        let dev_b = TempDevice::new("legacy_b");

        // 设备 A：一组 2 抽 legacy（1700000000） + 一条更早的独立 legacy（1600000000） + 一条缺少 category/poolId 的 import
        let (leg_a0, v_leg_a0) = sample_pull(None, None, "维什戴尔", 5, 1_700_000_000_000, 0, "legacy", None);
        let (leg_a1, v_leg_a1) = sample_pull(None, None, "阿米娅", 4, 1_700_000_000_000, 1, "legacy", None);
        let (leg_old, v_leg_old) = sample_pull(None, None, "古米", 3, 1_600_000_000_000, 0, "legacy", None);
        let (imp_k, v_imp) = sample_pull(
            Some("NORM_1"),
            Some("char_1035_wisdel"),
            "维什戴尔",
            5,
            1_700_000_500_000,
            0,
            "import",
            None,
        );

        // 设备 B：同一批 2 抽的官方 api 记录（时间戳差 2 秒，在 ±3s 窗口内） + 同 key 的完整 api 记录
        let (api_b0, v_api_b0) = sample_pull(
            Some("LIM_1"),
            Some("char_1035_wisdel"),
            "维什戴尔",
            5,
            1_700_000_002_000,
            0,
            "api",
            Some("limited"),
        );
        let (api_b1, v_api_b1) = sample_pull(
            Some("LIM_1"),
            Some("char_002_amiya"),
            "阿米娅",
            4,
            1_700_000_002_000,
            1,
            "api",
            Some("limited"),
        );
        let (api_upg_k, v_api_upg) = sample_pull(
            Some("NORM_1"),
            Some("char_1035_wisdel"),
            "维什戴尔",
            5,
            1_700_000_500_000,
            0,
            "api",
            Some("norm"),
        );
        assert_eq!(imp_k, api_upg_k);

        dev_a.write_config(&sample_config_json(
            &server.base_url(),
            "/arkcat",
            vec![sample_user_json("2000001", "博士#0001")],
            "2000001",
        ));
        dev_a.write_records(
            "2000001",
            json!({
                &leg_a0: v_leg_a0,
                &leg_a1: v_leg_a1,
                &leg_old: v_leg_old,
                &imp_k: v_imp,
            }),
        );
        sync_account_with_store(&dev_a.store, Some("2000001".into()))
            .await
            .unwrap();

        dev_b.write_config(&sample_config_json(
            &server.base_url(),
            "/arkcat",
            vec![sample_user_json("2000001", "博士#0001")],
            "2000001",
        ));
        dev_b.write_records(
            "2000001",
            json!({
                &api_b0: v_api_b0,
                &api_b1: v_api_b1,
                &api_upg_k: v_api_upg,
            }),
        );
        let res = sync_account_with_store(&dev_b.store, Some("2000001".into()))
            .await
            .unwrap();
        assert_eq!(res.status, "merged");

        let merged = dev_b.read_records_map("2000001");
        // 被 api 覆盖的 2 条 legacy 必须清除，不重叠的古米 legacy 保留，同 key 升级为 api
        assert_eq!(merged.len(), 4);
        assert!(!merged.contains_key(&leg_a0));
        assert!(!merged.contains_key(&leg_a1));
        assert!(merged.contains_key(&leg_old));
        assert!(merged.contains_key(&api_b0));
        assert!(merged.contains_key(&api_b1));
        assert_eq!(merged[&api_upg_k]["source"], "api");
        assert_eq!(merged[&api_upg_k]["category"], "norm");
    }

    #[tokio::test]
    async fn test_e2e_concurrent_write_race_412_retry_and_merge() {
        let server = MockWebDavServer::start("/dav");
        let dev_a = TempDevice::new("race_a");

        let (k1, p1) = sample_pull(Some("N1"), Some("c1"), "干员1", 5, 1_700_000_001_000, 0, "api", Some("norm"));
        let (k2, p2) = sample_pull(Some("N1"), Some("c2"), "干员2", 5, 1_700_000_002_000, 0, "api", Some("norm"));
        let (k3, p3) = sample_pull(Some("N1"), Some("c3"), "干员3", 4, 1_700_000_003_000, 0, "api", Some("norm"));

        dev_a.write_config(&sample_config_json(
            &server.base_url(),
            "/arkcat",
            vec![sample_user_json("2000001", "博士#0001")],
            "2000001",
        ));
        dev_a.write_records("2000001", json!({ &k1: p1 }));
        sync_account_with_store(&dev_a.store, Some("2000001".into()))
            .await
            .unwrap();

        // 设备 A 新增 P2，但在它 PUT 前一瞬间，模拟设备 B 抢先写入 {P1, P3}
        dev_a.write_records("2000001", json!({ &k1: p1, &k2: p2 }));
        let target_remote_path = server.full_path("arkcat/arknights/accounts/2000001.json");
        let concurrent_bundle = json!({
            "schema_version": 1,
            "account": {
                "key": "2000001",
                "provider": "hypergryph",
                "uid": "2000001",
                "roleId": {
                    "serverId": "1",
                    "serverName": "官服",
                    "nickName": "博士#0001",
                    "roleId": "2000001"
                }
            },
            "updatedAt": now_iso_string(),
            "records": {
                &k1: p1,
                &k3: p3
            }
        });
        let concurrent_bytes = serde_json::to_vec_pretty(&concurrent_bundle).unwrap();
        {
            let mut guard = server.state.lock().unwrap();
            let watch_path = target_remote_path.clone();
            guard.before_put_hook = Some(Box::new(move |put_path, st| {
                if put_path == watch_path {
                    st.seed_file(&watch_path, concurrent_bytes.clone());
                    true
                } else {
                    false
                }
            }));
        }

        let res = sync_account_with_store(&dev_a.store, Some("2000001".into()))
            .await
            .unwrap();
        assert_eq!(res.status, "merged");

        // 验证确实触发了 412 乐观锁重试，并且 P1/P2/P3 全部保留无丢失
        {
            let guard = server.state.lock().unwrap();
            assert_eq!(guard.precondition_failures, 1);
            let remote_text = String::from_utf8(guard.files[&target_remote_path].body.clone()).unwrap();
            let remote_bundle = parse_bundle_text(&remote_text).unwrap();
            let remote_map = remote_bundle.records.as_object().unwrap();
            assert_eq!(remote_map.len(), 3);
            assert!(remote_map.contains_key(&k1));
            assert!(remote_map.contains_key(&k2));
            assert!(remote_map.contains_key(&k3));
        }

        let local_map = dev_a.read_records_map("2000001");
        assert_eq!(local_map.len(), 3);
        assert!(local_map.contains_key(&k2));
        assert!(local_map.contains_key(&k3));
    }

    #[tokio::test]
    async fn test_e2e_concurrent_first_upload_and_manifest_race_412_retry() {
        let server = MockWebDavServer::start("/dav");
        let dev_a = TempDevice::new("first_race_a");

        let (k1, p1) = sample_pull(Some("N1"), Some("c1"), "干员1", 5, 1_700_000_001_000, 0, "api", Some("norm"));
        let (k2, p2) = sample_pull(Some("N1"), Some("c2"), "干员2", 5, 1_700_000_002_000, 0, "api", Some("norm"));

        dev_a.write_config(&sample_config_json(
            &server.base_url(),
            "/arkcat",
            vec![sample_user_json("2000001", "博士#0001")],
            "2000001",
        ));
        dev_a.write_records("2000001", json!({ &k1: p1 }));

        // 1. 首次创建账号文件并发：在 A 的 If-None-Match: * PUT 之前，B 抢先创建了 2000001.json（含 P2）
        let account_path = server.full_path("arkcat/arknights/accounts/2000001.json");
        let manifest_path = server.full_path("arkcat/arknights/manifest.json");
        let b_bundle = json!({
            "schema_version": 1,
            "account": {
                "key": "2000001",
                "provider": "hypergryph",
                "uid": "2000001",
                "roleId": {
                    "serverId": "1",
                    "serverName": "官服",
                    "nickName": "博士#0001",
                    "roleId": "2000001"
                }
            },
            "updatedAt": now_iso_string(),
            "records": { &k2: p2 }
        });
        let b_bundle_bytes = serde_json::to_vec_pretty(&b_bundle).unwrap();
        {
            let mut guard = server.state.lock().unwrap();
            let watch_account = account_path.clone();
            guard.before_put_hook = Some(Box::new(move |put_path, st| {
                if put_path == watch_account {
                    st.seed_file(&watch_account, b_bundle_bytes.clone());
                    true
                } else {
                    false
                }
            }));
        }

        let res = sync_account_with_store(&dev_a.store, Some("2000001".into()))
            .await
            .unwrap();
        assert_eq!(res.status, "merged");
        assert_eq!(dev_a.read_records_map("2000001").len(), 2);

        // 2. manifest.json 并发写入：A 新增 P3 更新 manifest 前，模拟 B 写入了另一账号 8888888 到 manifest
        let (k3, p3) = sample_pull(Some("N1"), Some("c3"), "干员3", 4, 1_700_000_003_000, 0, "api", Some("norm"));
        dev_a.write_records("2000001", json!({ &k1: p1, &k2: p2, &k3: p3 }));
        {
            let mut guard = server.state.lock().unwrap();
            let watch_manifest = manifest_path.clone();
            guard.before_put_hook = Some(Box::new(move |put_path, st| {
                if put_path == watch_manifest {
                    let mut m: ManifestFile = st
                        .files
                        .get(&watch_manifest)
                        .and_then(|f| serde_json::from_slice(&f.body).ok())
                        .unwrap_or_else(default_manifest);
                    m.accounts.insert(
                        "8888888".into(),
                        ManifestEntry {
                            path: "arknights/accounts/8888888.json".into(),
                            updated_at: now_iso_string(),
                            content_hash: "sha256:other".into(),
                        },
                    );
                    st.seed_file(&watch_manifest, serde_json::to_vec_pretty(&m).unwrap());
                    true
                } else {
                    false
                }
            }));
        }

        let res2 = sync_account_with_store(&dev_a.store, Some("2000001".into()))
            .await
            .unwrap();
        assert_eq!(res2.status, "uploaded");
        assert!(res2.manifest_updated);

        let guard = server.state.lock().unwrap();
        assert!(guard.precondition_failures >= 2);
        let manifest: ManifestFile =
            serde_json::from_slice(&guard.files[&manifest_path].body).unwrap();
        assert!(manifest.accounts.contains_key("2000001"));
        assert!(manifest.accounts.contains_key("8888888"));
    }

    #[tokio::test]
    async fn test_e2e_substantive_conflicts_pause_and_save_snapshots() {
        let server = MockWebDavServer::start("/dav");
        let dev = TempDevice::new("conflict_dev");
        dev.write_config(&sample_config_json(
            &server.base_url(),
            "/arkcat",
            vec![sample_user_json("2000001", "博士#0001")],
            "2000001",
        ));

        let (k1, p1_local) = sample_pull(
            Some("NORM_1"),
            Some("char_1035_wisdel"),
            "维什戴尔",
            5,
            1_700_000_001_000,
            0,
            "api",
            Some("norm"),
        );
        // 同 key 但核心字段 rarity 不同（5 vs 4）
        let (_, p1_remote_conflict) = sample_pull(
            Some("NORM_1"),
            Some("char_1035_wisdel"),
            "维什戴尔",
            4,
            1_700_000_001_000,
            0,
            "api",
            Some("norm"),
        );

        dev.write_records("2000001", json!({ &k1: p1_local }));
        let remote_path = server.full_path("arkcat/arknights/accounts/2000001.json");

        // Case A: 同 key 核心字段冲突
        {
            let mut guard = server.state.lock().unwrap();
            let bad_remote = json!({
                "schema_version": 1,
                "account": {
                    "key": "2000001",
                    "provider": "hypergryph",
                    "uid": "2000001",
                    "roleId": {
                        "serverId": "1",
                        "serverName": "官服",
                        "nickName": "博士#0001",
                        "roleId": "2000001"
                    }
                },
                "updatedAt": now_iso_string(),
                "records": { &k1: p1_remote_conflict }
            });
            guard.seed_file(&remote_path, serde_json::to_vec_pretty(&bad_remote).unwrap());
        }
        let err_a = sync_account_with_store(&dev.store, Some("2000001".into()))
            .await
            .unwrap_err();
        assert!(err_a.contains("存在字段差异"), "unexpected err: {}", err_a);
        assert!(dev.store.conflicts_dir().unwrap().join("2000001.local.json").exists());
        assert!(dev.store.conflicts_dir().unwrap().join("2000001.remote.json").exists());

        // Case B: 身份字段 UID 不一致
        {
            let mut guard = server.state.lock().unwrap();
            let wrong_uid = json!({
                "schema_version": 1,
                "account": {
                    "key": "2000001",
                    "provider": "hypergryph",
                    "uid": "9999999",
                    "roleId": {
                        "serverId": "1",
                        "serverName": "官服",
                        "nickName": "其他人",
                        "roleId": "2000001"
                    }
                },
                "updatedAt": now_iso_string(),
                "records": {}
            });
            guard.seed_file(&remote_path, serde_json::to_vec_pretty(&wrong_uid).unwrap());
        }
        let err_b = sync_account_with_store(&dev.store, Some("2000001".into()))
            .await
            .unwrap_err();
        assert!(err_b.contains("UID 不一致"), "unexpected err: {}", err_b);

        // Case C: 远端 JSON 损坏
        {
            let mut guard = server.state.lock().unwrap();
            guard.seed_file(&remote_path, b"{broken json".to_vec());
        }
        let err_c = sync_account_with_store(&dev.store, Some("2000001".into()))
            .await
            .unwrap_err();
        assert!(err_c.contains("远端账号文件结构损坏"), "unexpected err: {}", err_c);
    }

    #[tokio::test]
    async fn test_e2e_manifest_rebuild_and_multigame_endfield_isolation() {
        let server = MockWebDavServer::start("/dav");
        let dev = TempDevice::new("multigame_dev");

        // 预置终末地数据（同 user_key = 2000001）以及一个损坏的方舟 manifest.json
        let ef_manifest_path = server.full_path("arkcat/endfield/manifest.json");
        let ef_account_path = server.full_path("arkcat/endfield/accounts/2000001.json");
        let ak_manifest_path = server.full_path("arkcat/arknights/manifest.json");
        let ak_account_path = server.full_path("arkcat/arknights/accounts/2000001.json");

        let ef_manifest_bytes = br#"{"schema_version":1,"accounts":{"2000001":{"path":"endfield/accounts/2000001.json"}}}"#.to_vec();
        let ef_account_bytes = br#"{"schema_version":1,"game":"endfield","character":{},"weapon":{}}"#.to_vec();
        let ak_account = json!({
            "schema_version": 1,
            "account": {
                "key": "2000001",
                "provider": "hypergryph",
                "uid": "2000001",
                "roleId": {
                    "serverId": "1",
                    "serverName": "官服",
                    "nickName": "博士#0001",
                    "roleId": "2000001"
                }
            },
            "updatedAt": "2026-12-20T00:00:00.000Z",
            "records": {}
        });

        {
            let mut guard = server.state.lock().unwrap();
            guard.seed_file(&ef_manifest_path, ef_manifest_bytes.clone());
            guard.seed_file(&ef_account_path, ef_account_bytes.clone());
            guard.seed_file(&ak_manifest_path, b"corrupted-manifest".to_vec());
            guard.seed_file(&ak_account_path, serde_json::to_vec_pretty(&ak_account).unwrap());
        }

        dev.write_config(&sample_config_json(
            &server.base_url(),
            "/arkcat",
            vec![],
            "none",
        ));

        // 恢复列表应通过 PROPFIND 扫出方舟账号并自动重建 arknights/manifest.json，且丝毫不碰 endfield/*
        let accounts = list_restore_accounts_with_store(&dev.store).await.unwrap();
        assert_eq!(accounts.len(), 1);
        assert_eq!(accounts[0].key, "2000001");

        let guard = server.state.lock().unwrap();
        let rebuilt_ak_manifest: ManifestFile =
            serde_json::from_slice(&guard.files[&ak_manifest_path].body).unwrap();
        assert!(rebuilt_ak_manifest.accounts.contains_key("2000001"));
        assert_eq!(guard.files[&ef_manifest_path].body, ef_manifest_bytes);
        assert_eq!(guard.files[&ef_account_path].body, ef_account_bytes);
    }
}