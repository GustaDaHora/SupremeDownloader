use std::{io::{BufRead, BufReader, Write}, path::{Path, PathBuf}, process::Stdio};
use tauri::{Emitter, Manager};
use super::{append_log, managed_bin_dir, tool_path, tool_works, DownloadRequest, INSTALL_LOCK, new_command};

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

pub(super) fn install_tools(app: &tauri::AppHandle) -> Result<(), String> {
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


pub(super) fn start_download(app: tauri::AppHandle, request: DownloadRequest, url: String, filename: String) -> Result<(), String> {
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
