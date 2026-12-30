use serde::Serialize;
use std::{
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use tauri::{Emitter, Manager};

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
    Command::new(path)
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
    let status = Command::new("curl")
        .args([
            "--fail",
            "--location",
            "--retry",
            "3",
            "--silent",
            "--show-error",
            "--output",
        ])
        .arg(destination)
        .arg(url)
        .status()
        .map_err(|e| format!("Não foi possível iniciar curl: {e}"))?;
    if status.success() {
        let bytes = std::fs::metadata(destination).map(|m| m.len()).unwrap_or(0);
        eprintln!(
            "[tool-install] download complete: {bytes} bytes -> {}",
            destination.display()
        );
        if bytes == 0 {
            return Err("O arquivo baixado está vazio.".into());
        }
        Ok(())
    } else {
        eprintln!("[tool-install] download failed: status={status}");
        Err(format!(
            "Download do componente falhou ({status}). Verifique sua conexão."
        ))
    }
}

fn install_tools(app: &tauri::AppHandle) -> Result<(), String> {
    eprintln!(
        "[tool-install] started; platform={} arch={}",
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    let lock_path = app
        .path()
        .app_cache_dir()
        .map_err(|e| e.to_string())?
        .join("tool-install.lock");
    std::fs::create_dir_all(lock_path.parent().ok_or("Caminho de cache inválido.")?)
        .map_err(|e| e.to_string())?;
    let _lock = match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&lock_path)
    {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            eprintln!("[tool-install] another installation is already running; skipping duplicate request");
            return Err("A instalação já está em andamento.".into());
        }
        Err(error) => {
            return Err(format!(
                "Não foi possível criar o bloqueio da instalação: {error}"
            ))
        }
    };
    struct LockCleanup(PathBuf);
    impl Drop for LockCleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let _cleanup = LockCleanup(lock_path);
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
            let status = Command::new("powershell")
                .args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-Command",
                    "Expand-Archive -LiteralPath $args[0] -DestinationPath $args[1] -Force",
                ])
                .arg(&archive)
                .arg(&extracted)
                .status()
                .map_err(|e| e.to_string())?;
            if !status.success() {
                return Err("Não foi possível extrair o pacote FFmpeg.".into());
            }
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
            let status = Command::new("tar")
                .arg("-xJf")
                .arg(&archive)
                .arg("-C")
                .arg(&extracted)
                .status()
                .map_err(|e| format!("Não foi possível extrair FFmpeg: {e}"))?;
            if !status.success() {
                return Err("Não foi possível extrair o pacote FFmpeg.".into());
            }
            let found = find_file(&extracted, "ffmpeg").ok_or("ffmpeg não veio no pacote.")?;
            std::fs::copy(found, bin.join("ffmpeg")).map_err(|e| e.to_string())?;
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(bin.join("ffmpeg"), std::fs::Permissions::from_mode(0o755))
                .map_err(|e| e.to_string())?;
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
    let mut command = Command::new(ytdlp);
    command.arg("--ffmpeg-location").arg(ffmpeg);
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
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|e| format!("Não foi possível iniciar yt-dlp: {e}"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or("Falha ao ler progresso do download.")?;
    let app_handle = app.clone();
    std::thread::spawn(move || {
        for line in BufReader::new(stderr).lines().flatten() {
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
            } else if !line.trim().is_empty() {
                let _ = app_handle.emit("download-status", line);
            }
        }
        match child.wait() {
            Ok(status) if status.success() => {
                let _ = app_handle.emit("download-finished", ());
            }
            Ok(status) => {
                let _ = app_handle.emit("download-error", format!("yt-dlp terminou com código {status}. Confira se ffmpeg está instalado para conversão/mesclagem."));
            }
            Err(error) => {
                let _ = app_handle.emit("download-error", error.to_string());
            }
        }
    });
    Ok(())
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            if std::env::var_os("SUPREME_DOWNLOADER_INSTALL_ON_START").is_some() {
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    if let Err(error) = install_tools(&handle) {
                        eprintln!("[tool-install] fatal: {error}");
                        let _ = handle.emit("tools-install-error", error);
                    }
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            tool_status,
            install_managed_tools,
            start_download
        ])
        .run(tauri::generate_context!())
        .expect("failed to start Supreme Downloader");
}
