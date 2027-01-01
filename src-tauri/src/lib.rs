use tauri_plugin_opener::OpenerExt;
use serde::Serialize;
use std::{
    io::Write,
    sync::{Mutex, OnceLock},
};
use tauri::{Emitter, Manager};
#[cfg(target_os = "android")]
use tauri_plugin_ytdlp::YtdlpExt;
#[cfg(not(target_os = "android"))]
mod desktop;
#[cfg(not(target_os = "android"))]
use std::{path::{Path, PathBuf}, process::{Command, Stdio}};


static LOG_FILE: OnceLock<Mutex<Option<std::fs::File>>> = OnceLock::new();
// Lock em memória: é liberado sozinho se o app for fechado no meio da instalação.
#[cfg(not(target_os = "android"))]
static INSTALL_LOCK: Mutex<()> = Mutex::new(());

/// Cria um `Command` sem abrir janela de terminal no Windows.
#[cfg(not(target_os = "android"))]
fn new_command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

fn append_log(message: &str) {
    let Some(log) = LOG_FILE.get() else { return; };
    if let Ok(mut guard) = log.lock() {
        if let Some(file) = guard.as_mut() {
            let _ = writeln!(file, "{} {message}", chrono_like_timestamp());
            let _ = file.flush();
        }
    }
}

fn chrono_like_timestamp() -> String {
    // System timestamp formatted without another dependency; UNIX seconds keep logs sortable.
    format!("[{}]", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or_default())
}

#[tauri::command]
fn log_frontend(message: String) {
    append_log(&format!("[frontend] {}", message.chars().take(4000).collect::<String>()));
}

#[tauri::command]
fn export_debug_log(app: tauri::AppHandle) -> Result<String, String> {
    let source = app.path().app_log_dir().map_err(|e| e.to_string())?.join("application.log");
    let destination = app.path().document_dir().map_err(|e| e.to_string())?.join("SupremeDownloader-debug.txt");
    std::fs::create_dir_all(destination.parent().ok_or("Pasta Documents inválida")?).map_err(|e| e.to_string())?;
    if source.is_file() {
        std::fs::copy(&source, &destination).map_err(|e| format!("Não foi possível copiar o log: {e}"))?;
    } else {
        std::fs::write(&destination, "Nenhum log foi registrado nesta sessão.
").map_err(|e| e.to_string())?;
    }
    let _ = app.opener().open_path(destination.to_string_lossy().into_owned(), None::<&str>);
    Ok(destination.to_string_lossy().into_owned())
}

#[derive(Serialize)]
struct ToolStatus {
    yt_dlp: bool,
    ffmpeg: bool,
    platform: String,
    default_directory: String,
    directory_label: String,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct DownloadRequest {
    url: String,
    filename: String,
    directory: String,
    mode: String,
    video_quality: String,
    audio_quality: String,
}

#[cfg(not(target_os = "android"))]
fn managed_bin_dir(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    Ok(app
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?
        .join("tools")
        .join("bin"))
}

#[cfg(not(target_os = "android"))]
fn tool_path(app: &tauri::AppHandle, name: &str) -> Result<PathBuf, String> {
    let filename = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    };
    let managed = managed_bin_dir(app)?.join(filename);
    if managed.is_file() {
        return Ok(managed);
    }
    Ok(PathBuf::from(name))
}

#[cfg(not(target_os = "android"))]
fn tool_works(path: &Path) -> bool {
    let arg = if path
        .file_name()
        .and_then(|s| s.to_str())
        .is_some_and(|n| n.starts_with("ffmpeg"))
    {
        "-version"
    } else {
        "--version"
    };
    new_command(path)
        .arg(arg)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

#[tauri::command]
fn tool_status(app: tauri::AppHandle) -> Result<ToolStatus, String> {
    #[cfg(target_os = "android")]
    let location = app.ytdlp().download_location().map_err(|e| e.to_string())?;
    #[cfg(not(target_os = "android"))]
    let directory = app
        .path()
        .download_dir()
        .or_else(|_| app.path().app_data_dir())
        .map_err(|e| e.to_string())?;
    #[cfg(target_os = "android")]
    let (default_directory, directory_label) = (location.uri, location.label);
    #[cfg(not(target_os = "android"))]
    let (default_directory, directory_label) = (directory.to_string_lossy().into_owned(), directory.to_string_lossy().into_owned());
    #[cfg(target_os = "android")]
    let (yt_dlp, ffmpeg) = (true, true);
    #[cfg(not(target_os = "android"))]
    let (yt_dlp, ffmpeg) = (tool_works(&tool_path(&app, "yt-dlp")?), tool_works(&tool_path(&app, "ffmpeg")?));
    Ok(ToolStatus {
        yt_dlp,
        ffmpeg,
        platform: if cfg!(target_os = "android") { "android" } else { std::env::consts::OS }.to_string(),
        default_directory,
        directory_label,
    })
}

#[cfg(target_os = "android")]
#[tauri::command]
fn select_download_location(app: tauri::AppHandle) -> Result<tauri_plugin_ytdlp::DownloadLocation, String> {
    app.ytdlp().select_download_location().map_err(|e| e.to_string())
}


#[tauri::command]
fn install_managed_tools(app: tauri::AppHandle) -> Result<(), String> {
    #[cfg(target_os = "android")]
    { app.ytdlp().update().map_err(|e| e.to_string()) }
    #[cfg(not(target_os = "android"))]
    {
        std::thread::spawn(move || {
            if let Err(error) = desktop::install_tools(&app) {
                let _ = app.emit("tools-install-error", error);
            }
        });
        Ok(())
    }
}

fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    cleaned.trim().trim_matches('.').to_string()
}

#[tauri::command]
fn start_download(app: tauri::AppHandle, request: DownloadRequest) -> Result<(), String> {
    append_log("[download] request received");
    let url = request.url.trim().to_string();
    let filename = sanitize_filename(&request.filename);
    if url.is_empty() || !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("Informe uma URL http ou https válida.".into());
    }
    if filename.is_empty() {
        return Err("Informe um nome válido para o arquivo.".into());
    }
    if request.directory.trim().is_empty() {
        return Err("Selecione uma pasta de destino.".into());
    }
    #[cfg(target_os = "android")]
    {
        use tauri::ipc::Channel;
        let app_handle = app.clone();
        let channel = Channel::new(move |body: tauri::ipc::InvokeResponseBody| {
            let Ok(message) = body.deserialize::<serde_json::Value>() else { return Ok(()); };
            let _ = app_handle.emit("download-progress", serde_json::json!({
                "percent": message.get("percent").and_then(|v| v.as_f64()).unwrap_or(0.0),
                "speed": "",
                "eta": message.get("eta").map(ToString::to_string).unwrap_or_default()
            }));
            if let Some(line) = message.get("line").and_then(|v| v.as_str()) {
                let _ = app_handle.emit("download-status", line.to_string());
            }
            Ok(())
        });
        let native_request = tauri_plugin_ytdlp::DownloadRequest {
            url: url.to_string(), filename, directory: request.directory,
            mode: request.mode, video_quality: request.video_quality,
            audio_quality: request.audio_quality, on_event: channel,
        };
        std::thread::spawn(move || match app.ytdlp().download(native_request) {
            Ok(()) => { let _ = app.emit("download-finished", ()); }
            Err(error) => { let _ = app.emit("download-error", error.to_string()); }
        });
        return Ok(());
    }
    #[cfg(not(target_os = "android"))]
    return desktop::start_download(app, request, url, filename);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_ytdlp::init());
    #[cfg(not(target_os = "android"))]
    let builder = builder
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build());
    #[cfg(target_os = "android")]
    let builder = builder.invoke_handler(tauri::generate_handler![
        tool_status,
        install_managed_tools,
        start_download,
        log_frontend,
        export_debug_log,
        select_download_location
    ]);
    #[cfg(not(target_os = "android"))]
    let builder = builder.invoke_handler(tauri::generate_handler![
        tool_status,
        install_managed_tools,
        start_download,
        log_frontend,
        export_debug_log
    ]);
    builder
        .setup(|app| {
            let log_path = app.path().app_log_dir()?.join("application.log");
            std::fs::create_dir_all(log_path.parent().ok_or("Log directory missing")?)?;
            let file = std::fs::OpenOptions::new().create(true).append(true).open(&log_path)?;
            let _ = LOG_FILE.set(Mutex::new(Some(file)));
            append_log(&format!("[app] started os={} arch={}", std::env::consts::OS, std::env::consts::ARCH));
            #[cfg(not(target_os = "android"))]
            if std::env::var_os("SUPREME_DOWNLOADER_INSTALL_ON_START").is_some() {
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    if let Err(error) = desktop::install_tools(&handle) {
                        eprintln!("[tool-install] fatal: {error}");
                        append_log(&format!("[tool-install] fatal: {error}"));
                        let _ = handle.emit("tools-install-error", error);
                    }
                });
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("failed to start Supreme Downloader");
}
