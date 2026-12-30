use tauri_plugin_opener::OpenerExt;
use serde::Serialize;
use std::{
    io::{BufRead, BufReader, Write},
    sync::{Mutex, OnceLock},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use tauri::{Emitter, Manager};


static LOG_FILE: OnceLock<Mutex<Option<std::fs::File>>> = OnceLock::new();
// Lock em memória: é liberado sozinho se o app for fechado no meio da instalação.
static INSTALL_LOCK: Mutex<()> = Mutex::new(());

/// Cria um `Command` sem abrir janela de terminal no Windows.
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

fn managed_bin_dir(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    Ok(app
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?
        .join("tools")
        .join("bin"))
}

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
    let directory = app.path().app_data_dir().map_err(|e| e.to_string())?;
    #[cfg(not(target_os = "android"))]
    let directory = app
        .path()
        .download_dir()
        .or_else(|_| app.path().app_data_dir())
        .map_err(|e| e.to_string())?;
    Ok(ToolStatus {
        yt_dlp: tool_works(&tool_path(&app, "yt-dlp")?),
        ffmpeg: tool_works(&tool_path(&app, "ffmpeg")?),
        platform: std::env::consts::OS.to_string(),
        default_directory: directory.to_string_lossy().into_owned(),
    })
}

fn download_asset(url: &str, destination: &Path) -> Result<(), String> {
    eprintln!("[tool-install] download starting: {url}");
    append_log(&format!("[tool-install] download starting: {url}"));
    let client = reqwest::blocking::Client::builder()
        .user_agent("SupremeDownloader/2.0")
        .timeout(std::time::Duration::from_secs(900))
        .build()
        .map_err(|e| format!("Não foi possível preparar o download: {e}"))?;
    let mut response = client
        .get(url)
        .send()
        .and_then(reqwest::blocking::Response::error_for_status)
        .map_err(|e| format!("Falha ao baixar componente de {url}: {e}"))?;
    let mut file = std::fs::File::create(destination)
        .map_err(|e| format!("Não foi possível gravar {}: {e}", destination.display()))?;
    let bytes = std::io::copy(&mut response, &mut file)
        .map_err(|e| format!("Download incompleto de {url}: {e}"))?;
    file.flush()
        .map_err(|e| format!("Falha ao finalizar o arquivo: {e}"))?;
    eprintln!(
        "[tool-install] download complete: {bytes} bytes -> {}",
        destination.display()
    );
    if bytes == 0 {
        return Err("O arquivo baixado está vazio.".into());
    }
    Ok(())
}

fn install_tools(app: &tauri::AppHandle) -> Result<(), String> {
    append_log(&format!("[tool-install] started platform={} arch={}", std::env::consts::OS, std::env::consts::ARCH));
    eprintln!(
        "[tool-install] started; platform={} arch={}",
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    let _lock = match INSTALL_LOCK.try_lock() {
        Ok(guard) => guard,
        Err(std::sync::TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
        Err(std::sync::TryLockError::WouldBlock) => {
            return Err("A instalação já está em andamento.".into());
        }
    };
    #[cfg(target_os = "android")]
    {
        let _ = app;
        return Err(
            "A instalação Android exige binários NDK específicos ainda não incluídos.".into(),
        );
    }

    #[cfg(all(
        target_os = "linux",
        not(target_arch = "x86_64"),
        not(target_arch = "aarch64")
    ))]
    {
        let _ = app;
        return Err(
            "Instalação automática disponível atualmente para Linux x86_64 e aarch64.".into(),
        );
    }

    #[cfg(all(
        target_os = "windows",
        not(any(target_arch = "x86_64", target_arch = "aarch64"))
    ))]
    {
        let _ = app;
        return Err("Instalação automática disponível atualmente para Windows x64 e ARM64.".into());
    }

    #[cfg(any(target_os = "linux", target_os = "windows"))]
    {
        let bin = managed_bin_dir(app)?;
        eprintln!("[tool-install] managed bin directory: {}", bin.display());
        std::fs::create_dir_all(&bin).map_err(|e| e.to_string())?;
        let temp = app
            .path()
            .app_cache_dir()
            .map_err(|e| e.to_string())?
            .join("tool-install");
        std::fs::create_dir_all(&temp).map_err(|e| e.to_string())?;
        append_log("[tool-install] downloading yt-dlp");
        let _ = app.emit("tools-install-progress", "Baixando yt-dlp…");
        #[cfg(target_os = "windows")]
        let ytdlp_url = if cfg!(target_arch = "aarch64") {
            "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_arm64.exe"
        } else {
            "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe"
        };
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        let ytdlp_url = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_linux";
        #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
        let ytdlp_url =
            "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_linux_aarch64";
        let ytdlp_temp = temp.join(if cfg!(windows) {
            "yt-dlp.exe"
        } else {
            "yt-dlp"
        });
        download_asset(ytdlp_url, &ytdlp_temp)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&ytdlp_temp, std::fs::Permissions::from_mode(0o755))
                .map_err(|e| e.to_string())?;
        }

        append_log("[tool-install] downloading FFmpeg");
        let _ = app.emit(
            "tools-install-progress",
            "Baixando FFmpeg (o pacote tem cerca de 60–200 MB)…",
        );
        #[cfg(target_os = "windows")]
        let ffmpeg_url = if cfg!(target_arch = "aarch64") {
            "https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-winarm64-gpl.zip"
        } else {
            "https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip"
        };
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        let ffmpeg_url = "https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-linux64-gpl.tar.xz";
        #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
        let ffmpeg_url = "https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-linuxarm64-gpl.tar.xz";
        #[cfg(target_os = "windows")]
        let archive = temp.join("ffmpeg.zip");
        #[cfg(target_os = "linux")]
        let archive = temp.join("ffmpeg.tar.xz");
        download_asset(ffmpeg_url, &archive)?;
        let _ = app.emit(
            "tools-install-progress",
            "Extraindo e validando ferramentas…",
        );

        #[cfg(target_os = "windows")]
        {
            let extracted = temp.join("ffmpeg-extracted");
            std::fs::create_dir_all(&extracted).map_err(|e| e.to_string())?;
            let input = std::fs::File::open(&archive)
                .map_err(|e| format!("Não foi possível abrir o arquivo FFmpeg: {e}"))?;
            zip::ZipArchive::new(input)
                .and_then(|mut zip| zip.extract(&extracted))
                .map_err(|error| {
                    append_log(&format!("[tool-install] FFmpeg extraction failed: {error}"));
                    format!("Não foi possível extrair o pacote FFmpeg: {error}")
                })?;
            for executable in ["ffmpeg.exe", "ffprobe.exe"] {
                let found = find_file(&extracted, executable)
                    .ok_or_else(|| format!("{executable} não veio no pacote."))?;
                std::fs::copy(found, bin.join(executable)).map_err(|e| e.to_string())?;
            }
        }
        #[cfg(target_os = "linux")]
        {
            let extracted = temp.join("ffmpeg-extracted");
            std::fs::create_dir_all(&extracted).map_err(|e| e.to_string())?;
            let input = std::fs::File::open(&archive)
                .map_err(|e| format!("Não foi possível abrir o arquivo FFmpeg: {e}"))?;
            let decoder = xz2::read::XzDecoder::new(input);
            let mut tarball = tar::Archive::new(decoder);
            tarball.unpack(&extracted).map_err(|error| {
                append_log(&format!("[tool-install] FFmpeg extraction failed: {error}"));
                format!("Não foi possível extrair o pacote FFmpeg: {error}")
            })?;
            use std::os::unix::fs::PermissionsExt;
            for executable in ["ffmpeg", "ffprobe"] {
                let found = find_file(&extracted, executable)
                    .ok_or_else(|| format!("{executable} não veio no pacote."))?;
                let destination = bin.join(executable);
                std::fs::copy(found, &destination).map_err(|e| e.to_string())?;
                std::fs::set_permissions(destination, std::fs::Permissions::from_mode(0o755))
                    .map_err(|e| e.to_string())?;
            }
        }
        let final_ytdlp = bin.join(if cfg!(windows) {
            "yt-dlp.exe"
        } else {
            "yt-dlp"
        });
        std::fs::copy(&ytdlp_temp, &final_ytdlp).map_err(|e| e.to_string())?;
        let final_ffmpeg = tool_path(app, "ffmpeg")?;
        eprintln!(
            "[tool-install] validating yt-dlp at {}",
            final_ytdlp.display()
        );
        let ytdlp_ok = tool_works(&final_ytdlp);
        eprintln!("[tool-install] yt-dlp validation={ytdlp_ok}");
        eprintln!(
            "[tool-install] validating ffmpeg at {}",
            final_ffmpeg.display()
        );
        let ffmpeg_ok = tool_works(&final_ffmpeg);
        eprintln!("[tool-install] ffmpeg validation={ffmpeg_ok}");
        if !ytdlp_ok || !ffmpeg_ok {
            eprintln!("[tool-install] validation failed");
            return Err("A validação das ferramentas instaladas falhou.".into());
        }
        let _ = std::fs::remove_dir_all(temp);
        eprintln!("[tool-install] completed successfully");
        append_log("[tool-install] completed successfully");
        let _ = app.emit("tools-install-finished", ());
        Ok(())
    }
}

fn find_file(root: &Path, name: &str) -> Option<PathBuf> {
    for entry in std::fs::read_dir(root).ok()?.flatten() {
        let path = entry.path();
        if path.is_file() && path.file_name().and_then(|n| n.to_str()) == Some(name) {
            return Some(path);
        }
        if path.is_dir() {
            if let Some(found) = find_file(&path, name) {
                return Some(found);
            }
        }
    }
    None
}

#[tauri::command]
fn install_managed_tools(app: tauri::AppHandle) -> Result<(), String> {
    if std::env::consts::OS == "android" {
        return Err("Android ainda requer binários específicos para essa plataforma.".into());
    }
    std::thread::spawn(move || {
        if let Err(error) = install_tools(&app) {
            let _ = app.emit("tools-install-error", error);
        }
    });
    Ok(())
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
    let url = request.url.trim();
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
    std::fs::create_dir_all(&request.directory)
        .map_err(|e| format!("Não foi possível acessar a pasta de destino: {e}"))?;
    let ytdlp = tool_path(&app, "yt-dlp")?;
    let ffmpeg = tool_path(&app, "ffmpeg")?;
    if !tool_works(&ytdlp) {
        return Err(
            "yt-dlp não foi encontrado. Use Instalar ferramentas ou instale-o no PATH.".into(),
        );
    }

    let output = PathBuf::from(request.directory).join(format!("{filename}.%(ext)s"));
    let mut command = new_command(ytdlp);
    // Só informa o caminho da cópia gerenciada. Com o nome "ffmpeg" puro, o yt-dlp
    // procura um arquivo com esse nome em vez de consultar o PATH.
    if ffmpeg.is_absolute() {
        command.arg("--ffmpeg-location").arg(ffmpeg);
    }
    command.arg("--encoding").arg("utf-8");
    command.arg("--newline").arg("--no-playlist").arg("--retries").arg("10")
        .arg("--fragment-retries").arg("10").arg("--concurrent-fragments").arg("16")
        .arg("--progress-template").arg("download:PROGRESS:%(progress._percent_str)s|%(progress._speed_str)s|%(progress._eta_str)s")
        .arg("-o").arg(output);

    match request.mode.as_str() {
        "video" => {
            let q = request.video_quality.trim();
            let format = if q.is_empty() {
                "bestvideo[ext=mp4]/bestvideo".to_string()
            } else {
                format!("bestvideo[height<={q}][ext=mp4]/bestvideo[height<={q}]/bestvideo")
            };
            command.arg("-f").arg(format);
        }
        "audio" => {
            let quality = if request.audio_quality.trim().is_empty() {
                "320"
            } else {
                request.audio_quality.trim()
            };
            command
                .arg("-f")
                .arg("bestaudio/best")
                .arg("-x")
                .arg("--audio-format")
                .arg("mp3")
                .arg("--audio-quality")
                .arg(quality);
        }
        _ => {
            let q = request.video_quality.trim();
            let format = if q.is_empty() {
                "bestvideo[ext=mp4]+bestaudio/bestvideo+bestaudio/best".to_string()
            } else {
                format!("bestvideo[height<={q}][ext=mp4]+bestaudio/bestvideo[height<={q}]+bestaudio/best[height<={q}]/best")
            };
            command.arg("-f").arg(format).arg("--merge-output-format").arg("mp4")
                .arg("--postprocessor-args").arg("ffmpeg:-c:v libx264 -preset veryfast -crf 18 -pix_fmt yuv420p -movflags +faststart -c:a aac -b:a 192k");
        }
    }
    command
        .arg(url)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|e| { append_log(&format!("[download] spawn failed: {e}")); format!("Não foi possível iniciar yt-dlp: {e}") })?;
    let stdout = child
        .stdout
        .take()
        .ok_or("Falha ao ler progresso do download.")?;
    let stderr = child
        .stderr
        .take()
        .ok_or("Falha ao ler erros do download.")?;
    let app_handle = app.clone();
    std::thread::spawn(move || {
        // stderr é lido em paralelo para que nenhum dos dois pipes encha e trave o yt-dlp.
        let error_app = app_handle.clone();
        let error_reader = std::thread::spawn(move || {
            let mut last_error = None;
            for_each_line(stderr, |line| {
                append_log(&format!("[yt-dlp] {line}"));
                if line.starts_with("ERROR:") {
                    last_error = Some(line.to_string());
                }
                let _ = error_app.emit("download-status", line);
            });
            last_error
        });
        for_each_line(stdout, |line| {
            if let Some(data) = line.strip_prefix("PROGRESS:") {
                let fields: Vec<&str> = data.split('|').collect();
                let percent = fields
                    .first()
                    .unwrap_or(&"0%")
                    .trim()
                    .trim_end_matches('%')
                    .parse::<f32>()
                    .unwrap_or(0.0);
                let _ = app_handle.emit("download-progress", serde_json::json!({"percent": percent, "speed": fields.get(1).unwrap_or(&""), "eta": fields.get(2).unwrap_or(&"")}));
            } else {
                let _ = app_handle.emit("download-status", line);
            }
        });
        let last_error = error_reader.join().ok().flatten();
        match child.wait() {
            Ok(status) if status.success() => {
                append_log("[download] completed successfully");
                let _ = app_handle.emit("download-finished", ());
            }
            Ok(status) => {
                append_log(&format!("[download] yt-dlp exited with {status}"));
                let message = last_error
                    .unwrap_or_else(|| format!("yt-dlp terminou com {status}. Veja o log em Opções > Debug."));
                let _ = app_handle.emit("download-error", message);
            }
            Err(error) => {
                append_log(&format!("[download] wait failed: {error}"));
                let _ = app_handle.emit("download-error", error.to_string());
            }
        }
    });
    Ok(())
}

/// Lê linha a linha tolerando bytes que não são UTF-8 (comum no console do Windows).
fn for_each_line(reader: impl std::io::Read, mut handle: impl FnMut(&str)) {
    let mut reader = BufReader::new(reader);
    let mut buffer = Vec::new();
    while matches!(reader.read_until(b'\n', &mut buffer), Ok(n) if n > 0) {
        let line = String::from_utf8_lossy(&buffer);
        let line = line.trim_end();
        if !line.is_empty() {
            handle(line);
        }
        buffer.clear();
    }
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            let log_path = app.path().app_log_dir()?.join("application.log");
            std::fs::create_dir_all(log_path.parent().ok_or("Log directory missing")?)?;
            let file = std::fs::OpenOptions::new().create(true).append(true).open(&log_path)?;
            let _ = LOG_FILE.set(Mutex::new(Some(file)));
            append_log(&format!("[app] started os={} arch={}", std::env::consts::OS, std::env::consts::ARCH));
            if std::env::var_os("SUPREME_DOWNLOADER_INSTALL_ON_START").is_some() {
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    if let Err(error) = install_tools(&handle) {
                        eprintln!("[tool-install] fatal: {error}");
                        append_log(&format!("[tool-install] fatal: {error}"));
                        let _ = handle.emit("tools-install-error", error);
                    }
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            tool_status,
            install_managed_tools,
            start_download,
            log_frontend,
            export_debug_log
        ])
        .run(tauri::generate_context!())
        .expect("failed to start Supreme Downloader");
}
