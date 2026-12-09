use std::env;
use std::fs;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::{thread, time::Duration};
use tauri::command;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};

mod metadata;
mod proxy;
mod webdav;

#[cfg(target_os = "linux")]
const APP_IDENTIFIER: &str = "com.bhao.arkcat";

static USERDATA_DIR: OnceLock<PathBuf> = OnceLock::new();

pub(crate) fn get_userdata_dir() -> Result<PathBuf, String> {
    if let Some(dir) = USERDATA_DIR.get() {
        return Ok(dir.clone());
    }
    get_userdata_dir_fallback()
}

#[cfg(target_os = "linux")]
fn get_userdata_dir_fallback() -> Result<PathBuf, String> {
    let data_home = if let Some(path) = env::var_os("XDG_DATA_HOME") {
        PathBuf::from(path)
    } else if let Some(home) = env::var_os("HOME") {
        PathBuf::from(home).join(".local").join("share")
    } else {
        return Err("Unable to resolve data directory (XDG_DATA_HOME/HOME not set)".to_string());
    };

    let userdata_dir = data_home.join(APP_IDENTIFIER).join("userData");

    if !userdata_dir.exists() {
        fs::create_dir_all(&userdata_dir).map_err(|e| e.to_string())?;
    }
    Ok(userdata_dir)
}

#[cfg(target_os = "macos")]
fn get_userdata_dir_fallback() -> Result<PathBuf, String> {
    Err("userData dir not initialized (expected to be set in Tauri setup on macOS)".into())
}

#[cfg(all(not(target_os = "linux"), not(target_os = "macos")))]
fn get_userdata_dir_fallback() -> Result<PathBuf, String> {
    let exe_path = env::current_exe().map_err(|e| e.to_string())?;
    let exe_dir = exe_path.parent().ok_or("Unable to find exe directory")?;
    let userdata_dir = exe_dir.join("userData");

    if !userdata_dir.exists() {
        fs::create_dir_all(&userdata_dir).map_err(|e| e.to_string())?;
    }
    Ok(userdata_dir)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn init_userdata_dir(app: &AppHandle) -> Result<(), String> {
    if USERDATA_DIR.get().is_some() {
        return Ok(());
    }

    let app_data_dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let userdata_dir = app_data_dir.join("userData");

    if !userdata_dir.exists() {
        fs::create_dir_all(&userdata_dir).map_err(|e| e.to_string())?;
    }

    USERDATA_DIR
        .set(userdata_dir)
        .map_err(|_| "Unable to set userData directory".to_string())?;
    Ok(())
}

pub(crate) fn get_config_path() -> Result<PathBuf, String> {
    let root = get_userdata_dir()?;
    Ok(root.join("config.json"))
}

fn sanitize_account_key(key: &str) -> Result<String, String> {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return Err("账号标识不能为空".into());
    }
    if trimmed.contains('/') || trimmed.contains('\\') || trimmed.contains("..") {
        return Err("非法的账号标识".into());
    }
    Ok(trimmed.to_string())
}

pub(crate) fn get_record_path(account_key: &str) -> Result<PathBuf, String> {
    let safe_key = sanitize_account_key(account_key)?;
    let root = get_userdata_dir()?;
    let gacha_dir = root.join("gachaData").join("arknights");

    if !gacha_dir.exists() {
        fs::create_dir_all(&gacha_dir).map_err(|e| e.to_string())?;
    }

    Ok(gacha_dir.join(format!("{}.json", safe_key)))
}

#[tauri::command]
async fn open_login_window(app: AppHandle, provider: Option<String>) {
    let provider = provider.unwrap_or_else(|| "hypergryph".to_string());
    let label = format!("hg-login-{}", provider);
    let (login_url, auth_url_match, poll_url, title) = match provider.as_str() {
        "gryphline" => (
            "https://user.gryphline.com/",
            "as.gryphline.com/user/auth",
            "https://web-api.gryphline.com/cookie_store/account_token",
            "登录鹰角通行证（国际服）",
        ),
        _ => (
            "https://user.hypergryph.com/",
            "as.hypergryph.com/user/auth",
            "https://web-api.hypergryph.com/account/info/hg",
            "登录鹰角通行证",
        ),
    };

    if let Some(win) = app.get_webview_window(&label) {
        let _ = win.set_focus();
        return;
    }

    let script = r#"
      (function() {
        var hasSent = false;
        function sendToken(token) {
            if (hasSent || !token) return;
            hasSent = true;
            window.location.replace("http://tauri.localhost/login_success?token=" + token);
        }

        var originalOpen = XMLHttpRequest.prototype.open;
        var originalSend = XMLHttpRequest.prototype.send;
        XMLHttpRequest.prototype.open = function(method, url) {
            this._url = url;
            return originalOpen.apply(this, arguments);
        };
        XMLHttpRequest.prototype.send = function(body) {
            this.addEventListener('load', function() {
                try {
                    if (this._url && this._url.includes('__AUTH_URL_MATCH__')) {
                        var res = JSON.parse(this.responseText);
                        if (res.status === 0 && res.data && res.data.token) {
                            sendToken(res.data.token);
                        }
                    }
                } catch (e) { }
            });
            return originalSend.apply(this, arguments);
        };

        var originalFetch = window.fetch;
        window.fetch = async function(...args) {
            const response = await originalFetch(...args);
            try {
                const url = response.url;
                if (url && url.includes('__AUTH_URL_MATCH__')) {
                    const clone = response.clone();
                    clone.json().then(data => {
                        if (data.status === 0 && data.data && data.data.token) {
                            sendToken(data.data.token);
                        }
                    }).catch(e => {});
                }
            } catch (e) {}
            return response;
        };

        var timer = setInterval(function() {
            if (hasSent) { clearInterval(timer); return; }
            fetch("__POLL_URL__", {
                method: "GET",
                credentials: "include"
            })
            .then(res => res.json())
            .then(data => {
                if (data.code === 0 && data.data && data.data.content) {
                    sendToken(data.data.content);
                    clearInterval(timer);
                }
            })
            .catch(e => {});
        }, 1500);
      })();
    "#;
    let script = script
        .replace("__AUTH_URL_MATCH__", auth_url_match)
        .replace("__POLL_URL__", poll_url);

    let app_handle_for_nav = app.clone();
    let app_handle_for_event = app.clone();
    let label_for_close = label.clone();

    let win_builder = WebviewWindowBuilder::new(
        &app,
        label.clone(),
        WebviewUrl::External(login_url.parse().unwrap()),
    )
    .title(title)
    .inner_size(500.0, 700.0)
    .resizable(false)
    .initialization_script(script)
    .on_navigation(move |url| {
        let url_str = url.as_str();

        if url_str.starts_with("http://tauri.localhost/login_success") {
            if let Some(query_start) = url_str.find("token=") {
                let token = &url_str[query_start + 6..];
                let _ = app_handle_for_nav.emit("hg-login-success", token);

                let app_handle_clone = app_handle_for_nav.clone();
                let label_clone = label_for_close.clone();

                thread::spawn(move || {
                    thread::sleep(Duration::from_millis(500));

                    if let Some(win) = app_handle_clone.get_webview_window(&label_clone) {
                        let _ = win.close();
                    }
                });
            }
            return false;
        }

        true
    });

    #[cfg(debug_assertions)]
    let win_builder = win_builder.devtools(true);

    match win_builder.build() {
        Ok(win) => {
            let _ = win.clear_all_browsing_data();
            win.on_window_event(move |event| {
                if let WindowEvent::Destroyed = event {
                    let _ = app_handle_for_event.emit("hg-login-closed", ());
                }
            });
        }
        Err(e) => {
            eprintln!("无法创建登录窗口: {}", e);
        }
    }
}

#[command]
fn save_config(data: serde_json::Value) -> Result<String, String> {
    let file_path = get_config_path()?;
    let json_string = serde_json::to_string_pretty(&data).map_err(|e| e.to_string())?;
    fs::write(file_path, json_string).map_err(|e| e.to_string())?;
    Ok("Configuration saved successfully".into())
}

#[command]
fn read_config() -> Result<serde_json::Value, String> {
    let file_path = get_config_path()?;

    if !file_path.exists() {
        return Ok(serde_json::json!({}));
    }

    let content = fs::read_to_string(file_path).map_err(|e| e.to_string())?;
    let data: serde_json::Value = serde_json::from_str(&content).map_err(|e| e.to_string())?;
    Ok(data)
}

#[command]
fn read_ak_records(account_key: String) -> Result<serde_json::Value, String> {
    let file_path = get_record_path(&account_key)?;
    if !file_path.exists() {
        return Ok(serde_json::json!({ "records": {} }));
    }
    let content = fs::read_to_string(file_path).map_err(|e| e.to_string())?;
    let data: serde_json::Value = serde_json::from_str(&content).unwrap_or_else(|_| serde_json::json!({ "records": {} }));
    Ok(data)
}

#[command]
fn save_ak_records(account_key: String, data: serde_json::Value) -> Result<String, String> {
    let file_path = get_record_path(&account_key)?;
    let json_string = serde_json::to_string_pretty(&data).map_err(|e| e.to_string())?;
    fs::write(file_path, json_string).map_err(|e| e.to_string())?;
    Ok(format!("Account {} records saved", account_key))
}

#[command]
fn get_os() -> String {
    std::env::consts::OS.to_string()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .register_asynchronous_uri_scheme_protocol("arkcat", |ctx, request, responder| {
            metadata::handle_asset_protocol(ctx.app_handle().clone(), request, responder);
        })
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_http::init())
        .plugin(tauri_plugin_fs::init())
        .invoke_handler(tauri::generate_handler![
            save_config,
            read_config,
            read_ak_records,
            save_ak_records,
            get_os,
            open_login_window,
            webdav::webdav_test_connection,
            webdav::webdav_sync_account,
            webdav::webdav_list_restore_accounts,
            webdav::webdav_restore_accounts,
            metadata::metadata_load_local,
            metadata::metadata_check_update,
            metadata::metadata_sync_core,
            metadata::metadata_cache_stats,
            metadata::metadata_clear_image_cache,
            proxy::proxy_test_connection,
            proxy::fetch_latest_github_release
        ])
        .setup(|app| {
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            init_userdata_dir(&app.handle())
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;

            if cfg!(debug_assertions) {
                app.handle().plugin(
                    tauri_plugin_log::Builder::default()
                        .level(log::LevelFilter::Info)
                        .build(),
                )?;
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
