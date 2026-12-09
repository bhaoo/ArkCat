use crate::{get_config_path, get_record_path, get_userdata_dir};
use chrono::{SecondsFormat, Utc};
use reqwest::{Client, Method, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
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
    Existing(ManifestFile),
    Missing,
    Invalid,
}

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

fn load_config_data() -> Result<AppConfigData, String> {
    let path = get_config_path()?;
    if !path.exists() {
        return Ok(AppConfigData::default());
    }

    let content = fs::read_to_string(path).map_err(|e| e.to_string())?;
    let mut config: AppConfigData = serde_json::from_str(&content).map_err(|e| e.to_string())?;
    normalize_config(&mut config)?;
    Ok(config)
}

fn save_config_data(config: &AppConfigData) -> Result<(), String> {
    let path = get_config_path()?;
    let json = serde_json::to_string_pretty(config).map_err(|e| e.to_string())?;
    fs::write(path, json).map_err(|e| e.to_string())
}

fn load_local_record_value(user_key: &str) -> Result<Value, String> {
    let path = get_record_path(user_key)?;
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

fn write_bundle_to_local_record(user_key: &str, bundle: &AccountBundle) -> Result<(), String> {
    let path = get_record_path(user_key)?;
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

fn build_local_bundle(user: &AppUser) -> Result<AccountBundle, String> {
    let full_data = load_local_record_value(&user.key)?;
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

fn record_score(value: &Value) -> usize {
    value
        .as_object()
        .map(|obj| {
            obj.values()
                .filter(|item| {
                    if item.is_null() {
                        return false;
                    }
                    if let Some(text) = item.as_str() {
                        return !text.trim().is_empty();
                    }
                    true
                })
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

fn merge_ak_records_map(local: &Value, remote: &Value) -> Value {
    let mut merged = Map::new();
    if let Some(obj) = local.as_object() {
        for (k, v) in obj {
            merged.insert(k.clone(), v.clone());
        }
    }
    if let Some(obj) = remote.as_object() {
        for (k, v) in obj {
            match merged.get(k) {
                Some(existing) => {
                    let chosen = pick_better_ak_record(existing, v);
                    merged.insert(k.clone(), chosen);
                }
                None => {
                    merged.insert(k.clone(), v.clone());
                }
            }
        }
    }
    Value::Object(merged)
}

fn bundle_has_fields_missing_from(source: &AccountBundle, target: &AccountBundle) -> bool {
    let Some(src_obj) = source.records.as_object() else {
        return false;
    };
    let Some(tgt_obj) = target.records.as_object() else {
        return !src_obj.is_empty();
    };
    src_obj.iter().any(|(k, v)| match tgt_obj.get(k) {
        None => true,
        Some(tv) => ak_source_rank(v) > ak_source_rank(tv) || record_score(v) > record_score(tv),
    })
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

fn validate_record_conflicts(_local: &AccountBundle, _remote: &AccountBundle) -> Result<(), String> {
    Ok(())
}

fn merge_bundles(local: &AccountBundle, remote: &AccountBundle) -> Result<AccountBundle, String> {
    validate_identity(local, remote)?;
    let records = merge_ak_records_map(&local.records, &remote.records);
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
    user_key: &str,
    local_value: &Value,
    remote_value: &Value,
) -> Result<(), String> {
    let dir = get_userdata_dir()?.join("webdavConflicts");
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

    async fn get_text_relative(&self, relative_path: &str) -> Result<Option<String>, String> {
        let response = self
            .send(Method::GET, self.url_for_relative(relative_path))
            .await?;
        match response.status() {
            StatusCode::OK => response.text().await.map(Some).map_err(|e| e.to_string()),
            StatusCode::NOT_FOUND => Ok(None),
            status => Err(format!("GET {} 失败: {}", relative_path, status)),
        }
    }

    async fn send_put_json(&self, relative_path: &str, body: String) -> Result<StatusCode, String> {
        let response = self
            .client
            .request(Method::PUT, self.url_for_relative(relative_path))
            .basic_auth(&self.username, Some(&self.password))
            .header("Content-Type", "application/json; charset=utf-8")
            .body(body)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        Ok(response.status())
    }

    async fn put_json_relative<T: Serialize>(
        &self,
        relative_path: &str,
        payload: &T,
    ) -> Result<(), String> {
        let body = serde_json::to_string_pretty(payload).map_err(|e| e.to_string())?;
        let status = self.send_put_json(relative_path, body.clone()).await?;
        let final_status = if status == StatusCode::CONFLICT {
            self.ensure_parent_collections_relative(relative_path).await?;
            self.send_put_json(relative_path, body).await?
        } else {
            status
        };

        match final_status {
            StatusCode::OK | StatusCode::CREATED | StatusCode::NO_CONTENT => Ok(()),
            status => Err(format!("PUT {} 失败: {}", relative_path, status)),
        }
    }

    async fn load_manifest_state(&self, game: &str) -> Result<ManifestLoadState, String> {
        let manifest_path = game_manifest_relative_path(game);
        let Some(text) = self.get_text_relative(&manifest_path).await? else {
            return Ok(ManifestLoadState::Missing);
        };

        match serde_json::from_str::<ManifestFile>(&text) {
            Ok(mut manifest) => {
                if manifest.schema_version == 0 {
                    manifest.schema_version = 1;
                }
                Ok(ManifestLoadState::Existing(manifest))
            }
            Err(_) => Ok(ManifestLoadState::Invalid),
        }
    }

    async fn download_account_text_for_key(
        &self,
        game: &str,
        user_key: &str,
        manifest: Option<&ManifestFile>,
    ) -> Result<Option<(String, String)>, String> {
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
            if let Some(text) = self.get_text_relative(&path).await? {
                return Ok(Some((path, text)));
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
    let state = client.load_manifest_state(game).await?;
    let mut warning = None;
    let mut manifest = match state {
        ManifestLoadState::Existing(manifest) => manifest,
        ManifestLoadState::Missing => {
            let bundles = scan_remote_bundles(client, game).await?;
            if bundles.is_empty() {
                default_manifest()
            } else {
                warning = Some("manifest.json 缺失，已按账号文件重建".into());
                build_manifest_from_bundles(game, &bundles)?
            }
        }
        ManifestLoadState::Invalid => {
            let bundles = scan_remote_bundles(client, game).await?;
            warning = Some("manifest.json 损坏，已按账号文件重建".into());
            if bundles.is_empty() {
                default_manifest()
            } else {
                build_manifest_from_bundles(game, &bundles)?
            }
        }
    };
    manifest.schema_version = 1;
    manifest
        .accounts
        .insert(bundle.account.key.clone(), build_manifest_entry(game, bundle)?);
    client
        .put_json_relative(&game_manifest_relative_path(game), &manifest)
        .await?;
    Ok(warning)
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

#[command]
pub async fn webdav_test_connection() -> Result<Value, String> {
    let config = load_config_data()?;
    let webdav = extract_webdav_config(&config)?;
    let client = WebDavClient::new(&webdav)?;
    client.ensure_structure(GAME_NAMESPACE).await?;

    let manifest_path = game_manifest_relative_path(GAME_NAMESPACE);
    let manifest = match client.load_manifest_state(GAME_NAMESPACE).await? {
        ManifestLoadState::Existing(manifest) => manifest,
        ManifestLoadState::Missing => default_manifest(),
        ManifestLoadState::Invalid => {
            return Err("远端 manifest.json 结构错误，请先修复后再重试".into())
        }
    };

    client.put_json_relative(&manifest_path, &manifest).await?;
    match client.load_manifest_state(GAME_NAMESPACE).await? {
        ManifestLoadState::Existing(_) => Ok(json!({ "ok": true })),
        _ => Err("manifest.json 写入后无法再次读取".into()),
    }
}

#[command]
pub async fn webdav_sync_account(user_key: Option<String>) -> Result<WebDavSyncResult, String> {
    let mut config = load_config_data()?;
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

    let local_bundle = build_local_bundle(&user)?;
    let local_hash = bundle_hash(&local_bundle)?;
    let state = config
        .webdav_state
        .get(&target_key)
        .cloned()
        .unwrap_or_default();
    let has_previous_state = config.webdav_state.contains_key(&target_key);

    let manifest_state = client.load_manifest_state(GAME_NAMESPACE).await?;
    let manifest = match &manifest_state {
        ManifestLoadState::Existing(manifest) => Some(manifest),
        _ => None,
    };

    let remote_payload = client
        .download_account_text_for_key(GAME_NAMESPACE, &target_key, manifest)
        .await?;
    let remote_bundle = if let Some((_path, text)) = remote_payload.as_ref() {
        match parse_bundle_text(text) {
            Ok(bundle) => Some(bundle),
            Err(error) => {
                let remote_value = match serde_json::from_str::<Value>(text) {
                    Ok(raw) => json!({
                        "parseError": error,
                        "raw": raw,
                    }),
                    Err(_) => json!({
                        "parseError": error,
                        "rawText": text,
                    }),
                };
                let _ = save_conflict_snapshots(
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
                &target_key,
                &bundle_to_value(&local_bundle),
                &bundle_to_value(remote_bundle),
            );
            return Err(format!("存在账号冲突，已暂停同步：{}", error));
        }
        if let Err(error) = validate_record_conflicts(&local_bundle, remote_bundle) {
            let _ = save_conflict_snapshots(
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
            save_config_data(&config)?;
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
            client
                .put_json_relative(
                    &account_relative_path(GAME_NAMESPACE, &target_key),
                    &bundle_to_remote_value(&final_bundle),
                )
                .await?;
            write_bundle_to_local_record(&target_key, &final_bundle)?;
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
            write_bundle_to_local_record(&target_key, &remote_bundle)?;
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
                        &target_key,
                        &bundle_to_value(&local_bundle),
                        &bundle_to_value(&remote_bundle),
                    );
                    return Err(format!("检测到账号冲突，已暂停同步：{}", error));
                }
            };
            client
                .put_json_relative(
                    &account_relative_path(GAME_NAMESPACE, &target_key),
                    &bundle_to_remote_value(&merged),
                )
                .await?;
            write_bundle_to_local_record(&target_key, &merged)?;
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
    save_config_data(&config)?;

    let message = match action.as_str() {
        "uploaded" => "本地账号数据已上传到 WebDAV。".to_string(),
        "downloaded" => "已使用 WebDAV 远端数据覆盖本地账号数据。".to_string(),
        "merged" => "检测到双端变更，已完成自动并集合并。".to_string(),
        _ => "同步完成。".to_string(),
    };

    Ok(WebDavSyncResult {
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
    })
}

#[command]
pub async fn webdav_list_restore_accounts() -> Result<Vec<WebDavRestoreAccount>, String> {
    let config = load_config_data()?;
    let webdav = extract_webdav_config(&config)?;
    let client = WebDavClient::new(&webdav)?;
    client.ensure_structure(GAME_NAMESPACE).await?;

    let manifest_state = client.load_manifest_state(GAME_NAMESPACE).await?;
    let mut by_key: BTreeMap<String, AccountBundle> = BTreeMap::new();

    if let ManifestLoadState::Existing(manifest) = &manifest_state {
        for key in manifest.accounts.keys() {
            let Some((_path, text)) = client
                .download_account_text_for_key(GAME_NAMESPACE, key, Some(manifest))
                .await?
            else {
                continue;
            };
            if let Ok(bundle) = parse_bundle_text(&text) {
                by_key.insert(bundle.account.key.clone(), bundle);
            }
        }
    }

    for bundle in scan_remote_bundles(&client, GAME_NAMESPACE).await? {
        by_key.insert(bundle.account.key.clone(), bundle);
    }

    let bundles: Vec<_> = by_key.into_values().collect();
    if !bundles.is_empty() {
        let manifest = build_manifest_from_bundles(GAME_NAMESPACE, &bundles)?;
        let _ = client
            .put_json_relative(&game_manifest_relative_path(GAME_NAMESPACE), &manifest)
            .await;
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
pub async fn webdav_restore_accounts(keys: Vec<String>) -> Result<WebDavRestoreResult, String> {
    let selected_keys = keys
        .into_iter()
        .map(|item| normalize_string(&item))
        .filter(|item| !item.is_empty())
        .collect::<Vec<_>>();
    if selected_keys.is_empty() {
        return Err("请至少选择一个远端账号".into());
    }

    let mut config = load_config_data()?;
    let webdav = extract_webdav_config(&config)?;
    let client = WebDavClient::new(&webdav)?;
    client.ensure_structure(GAME_NAMESPACE).await?;

    let manifest_state = client.load_manifest_state(GAME_NAMESPACE).await?;
    let manifest = match &manifest_state {
        ManifestLoadState::Existing(manifest) => Some(manifest),
        _ => None,
    };

    let mut restored = Vec::new();

    for key in selected_keys {
        let Some((_path, text)) = client
            .download_account_text_for_key(GAME_NAMESPACE, &key, manifest)
            .await?
        else {
            return Err(format!("远端账号文件不存在：{}", key));
        };
        let bundle = parse_bundle_text(&text).map_err(|_| format!("远端账号文件损坏：{}", key))?;
        write_bundle_to_local_record(&bundle.account.key, &bundle)?;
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

    save_config_data(&config)?;
    Ok(WebDavRestoreResult {
        restored,
        current_user: config.current_user,
    })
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
            account_relative_path("arknights", "7029478"),
            "arknights/accounts/7029478.json"
        );
        assert_eq!(
            game_manifest_relative_path("endfield"),
            "endfield/manifest.json"
        );
        assert_eq!(
            account_relative_path("endfield", "7029478"),
            "endfield/accounts/7029478.json"
        );

        assert!(is_game_account_path(
            "arknights",
            "arknights/accounts/7029478.json"
        ));
        assert!(!is_game_account_path(
            "arknights",
            "endfield/accounts/7029478.json"
        ));
        assert!(!is_game_account_path(
            "arknights",
            "arknights/manifest.json"
        ));
        assert!(!is_game_account_path(
            "arknights",
            "arknights/accounts/nested/7029478.json"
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
          <d:response><d:href>/dav/arkcat/arknights/accounts/7029478.json</d:href></d:response>
          <d:response><d:href>https://dav.jianguoyun.com/dav/arkcat/arknights/accounts/123456_789.json</d:href></d:response>
          <d:response><d:href>/dav/arkcat/endfield/accounts/7029478.json</d:href></d:response>
        </d:multistatus>"#;

        let ak_paths = extract_account_paths_from_propfind(xml, "/dav/arkcat", "arknights");
        assert_eq!(
            ak_paths,
            vec![
                "arknights/accounts/123456_789.json",
                "arknights/accounts/7029478.json"
            ]
        );

        let ef_paths = extract_account_paths_from_propfind(xml, "/dav/arkcat", "endfield");
        assert_eq!(ef_paths, vec!["endfield/accounts/7029478.json"]);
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
}