import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import { getVersion } from "@tauri-apps/api/app";
import { openUrl } from "@tauri-apps/plugin-opener";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { relaunch } from "@tauri-apps/plugin-process";
import "./style.css";

type ToolStatus = { yt_dlp: boolean; ffmpeg: boolean; platform: string; default_directory: string; directory_label: string };
type DownloadLocation = { uri: string; label: string };
type Progress = { percent: number; speed: string; eta: string };

const app = document.querySelector<HTMLDivElement>("#app")!;
app.innerHTML = `
  <main class="shell">
    <header class="topbar"><div class="brand-mark">↓</div><div><p class="eyebrow">SUPREME DOWNLOADER</p><h1>Seu conteúdo, do seu jeito.</h1></div><button id="options-button" class="secondary options-button" aria-expanded="false">Opções ▾</button><div id="options-menu" class="options-menu hidden"><button id="debug-log" class="menu-option">Debug</button></div><span class="version">V2</span></header>
    <aside id="update-card" class="update-card hidden"><div class="update-copy"><b id="update-title">Atualização disponível</b><small id="update-detail">Baixando em segundo plano…</small></div><button id="apply-update" class="secondary hidden">Reiniciar para atualizar</button></aside>
    <section class="panel">
      <div class="section-title"><span class="step">01</span><div><h2>Origem</h2><p>Cole o link do vídeo ou transmissão.</p></div></div>
      <label class="field-label" for="url">URL do conteúdo</label><input id="url" type="url" placeholder="https://youtube.com/watch?v=..." autocomplete="url" />
      <label class="field-label" for="filename">Nome do arquivo</label><input id="filename" type="text" placeholder="Meu vídeo" />
      <div class="section-title format-heading"><span class="step">02</span><div><h2>Formato</h2><p>Escolha o que deseja salvar.</p></div></div>
      <div class="formats" role="radiogroup" aria-label="Formato do download">
        <label class="format-card"><input type="radio" name="mode" value="av" checked /><span class="format-icon">▣</span><span><b>Vídeo + áudio</b><small>MP4 compatível</small></span></label>
        <label class="format-card"><input type="radio" name="mode" value="video" /><span class="format-icon">▶</span><span><b>Apenas vídeo</b><small>Sem faixa de áudio</small></span></label>
        <label class="format-card"><input type="radio" name="mode" value="audio" /><span class="format-icon">♫</span><span><b>Apenas áudio</b><small>Converter para MP3</small></span></label>
      </div>
      <div class="quality-grid"><div><label class="field-label" for="video-quality">Qualidade do vídeo</label><select id="video-quality"><option value="">Máxima disponível</option><option>2160</option><option>1440</option><option>1080</option><option>720</option><option>480</option><option>360</option></select></div><div><label class="field-label" for="audio-quality">Áudio MP3</label><select id="audio-quality"><option>320</option><option>256</option><option>192</option><option>128</option></select></div></div>
      <div class="section-title destination-heading"><span class="step">03</span><div><h2>Destino</h2><p>Escolha onde salvar o arquivo.</p></div></div>
      <div class="destination"><div class="folder-icon">▰</div><div class="destination-copy"><b id="folder-label">Carregando pasta padrão…</b><small>Os downloads ficam nesta pasta</small></div><button id="choose-folder" class="secondary">Escolher</button></div>
      <div id="tool-manager" class="tool-manager"><div><b>Ferramentas de download</b><small id="tool-detail">Verificando yt-dlp e FFmpeg…</small></div><button id="install-tools" class="secondary">Instalar / atualizar</button></div>
      <button id="download" class="primary"><span>Iniciar download</span><span class="arrow">↗</span></button>
      <div id="progress-area" class="progress-area hidden"><div class="progress-heading"><span id="status">Preparando download…</span><b id="percent">0%</b></div><div class="progress-track"><div id="progress-fill"></div></div><div class="progress-meta"><span id="speed"></span><span id="eta"></span></div></div>
      <div id="notice" class="notice hidden" role="status"></div>
    </section>
    <footer><span class="status-dot"></span><span id="tools-status">Verificando dependências…</span><span class="footer-platform" id="platform"></span></footer>
  </main>`;

const byId = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
byId<HTMLButtonElement>("options-button").addEventListener("click", () => {
  const menu = byId("options-menu");
  const open = menu.classList.toggle("hidden") === false;
  byId("options-button").setAttribute("aria-expanded", String(open));
});
byId<HTMLButtonElement>("debug-log").addEventListener("click", async () => {
  try {
    const path = await invoke<string>("export_debug_log");
    showNotice(`Log salvo em ${path} e aberto.`, "success");
  } catch (error) { showNotice(`Falha ao exportar log: ${String(error)}`, "error"); }
});
let directory = "";
let busy = false;
const downloadButton = byId<HTMLButtonElement>("download");
const notice = byId<HTMLDivElement>("notice");
let pendingUpdate: Update | null = null;
let androidUpdateUrl: string | null = null;

function record(message: unknown) {
  const line = `[${new Date().toISOString()}] ${String(message)}`;
  void invoke("log_frontend", { message: line }).catch(() => {});
}
window.addEventListener("error", (event) => record(`Uncaught error: ${event.message} (${event.filename}:${event.lineno})`));
window.addEventListener("unhandledrejection", (event) => record(`Unhandled rejection: ${String(event.reason)}`));

function showNotice(text: string, kind = "info") {
  record(`[${kind}] ${text}`);
  notice.textContent = text;
  notice.className = `notice ${kind}`;
}

try {
  record("Aplicativo iniciado; verificando dependências.");
  const status = await invoke<ToolStatus>("tool_status");
  directory = status.default_directory;
  byId("folder-label").textContent = status.directory_label;
  byId("platform").textContent = status.platform;
  document.body.classList.toggle("android", status.platform === "android");
  const missing = [!status.yt_dlp && "yt-dlp", !status.ffmpeg && "FFmpeg"].filter(Boolean);
  byId("tools-status").textContent = missing.length ? `Faltando: ${missing.join(" e ")}` : "Dependências prontas";
  byId("tool-detail").textContent = missing.length ? `Faltam ${missing.join(" e ")}. Instalação automática disponível.` : "yt-dlp e FFmpeg prontos para uso.";
  document.querySelector("footer")?.classList.toggle("warning", missing.length > 0);
  if (status.platform === "android") {
    byId("install-tools").textContent = "Atualizar yt-dlp";
    byId("tool-detail").textContent = "FFmpeg incluído no aplicativo. Toque para atualizar yt-dlp.";
    byId<HTMLButtonElement>("choose-folder").textContent = "Alterar";
    document.querySelector('.format-card input[value="video"]')?.closest(".format-card")?.classList.add("hidden");
    document.querySelector(".destination-copy small")!.textContent = "Os vídeos são salvos em Downloads ou na pasta escolhida";
    void checkForAndroidUpdate();
  } else {
    void checkForUpdates();
  }
} catch (error) {
  byId("tools-status").textContent = "Não foi possível verificar as dependências";
  showNotice(String(error), "error");
}

type GithubRelease = {
  tag_name: string;
  prerelease: boolean;
  assets: Array<{ name: string; browser_download_url: string }>;
};

function compareVersions(left: string, right: string) {
  const parse = (version: string) => version.replace(/^v/, "").split(".").map((part) => Number.parseInt(part, 10));
  const a = parse(left);
  const b = parse(right);
  for (let index = 0; index < Math.max(a.length, b.length); index += 1) {
    const difference = (a[index] ?? 0) - (b[index] ?? 0);
    if (difference !== 0) return Math.sign(difference);
  }
  return 0;
}

async function checkForAndroidUpdate() {
  try {
    const response = await fetch("https://api.github.com/repos/GustaDaHora/SupremeDownloader/releases/latest", {
      headers: { Accept: "application/vnd.github+json" },
      cache: "no-store",
    });
    if (!response.ok) throw new Error(`GitHub respondeu ${response.status}`);
    const release = await response.json() as GithubRelease;
    const currentVersion = await getVersion();
    if (release.prerelease || compareVersions(release.tag_name, currentVersion) <= 0) return;
    const apk = release.assets.find((asset) => asset.name === `SupremeDownloader-${release.tag_name}-android-arm64-debug.apk`);
    if (!apk) return;

    androidUpdateUrl = apk.browser_download_url;
    byId("update-card").classList.remove("hidden");
    byId("update-title").textContent = `Atualização ${release.tag_name} disponível`;
    byId("update-detail").textContent = "Toque para baixar. O Android pedirá confirmação para instalar.";
    const button = byId<HTMLButtonElement>("apply-update");
    button.textContent = "Baixar atualização";
    button.classList.remove("hidden");
  } catch (error) {
    record(`Falha ao verificar atualização Android: ${String(error)}`);
  }
}

async function checkForUpdates() {
  try {
    const update = await check();
    if (!update) return;
    byId("update-card").classList.remove("hidden");
    byId("update-title").textContent = `Baixando atualização ${update.version}`;
    byId("update-detail").textContent = "Verificando e baixando o pacote assinado…";
    let downloaded = 0;
    let total = 0;
    await update.download((event) => {
      if (event.event === "Started") total = event.data.contentLength ?? 0;
      else if (event.event === "Progress") downloaded += event.data.chunkLength;
      const pct = total > 0 ? ` ${Math.floor(downloaded / total * 100)}%` : "";
      byId("update-detail").textContent = `Download da atualização em andamento${pct}`;
    });
    pendingUpdate = update;
    byId("update-title").textContent = `Atualização ${update.version} pronta`;
    byId("update-detail").textContent = "O download terminou e a assinatura foi validada.";
    byId<HTMLButtonElement>("apply-update").classList.remove("hidden");
  } catch (error) {
    record(`Falha ao verificar/baixar atualização: ${String(error)}`);
    console.warn("Falha ao verificar/baixar atualização:", error);
    byId("update-card").classList.add("hidden");
  }
}

byId<HTMLButtonElement>("apply-update").addEventListener("click", async () => {
  if (androidUpdateUrl) {
    try {
      await openUrl(androidUpdateUrl);
    } catch (error) {
      byId("update-detail").textContent = `Não foi possível abrir o download: ${String(error)}`;
    }
    return;
  }
  if (!pendingUpdate) return;
  const button = byId<HTMLButtonElement>("apply-update");
  button.disabled = true;
  button.textContent = "Aplicando…";
  try {
    await pendingUpdate.install();
    await relaunch();
  } catch (error) {
    button.disabled = false;
    button.textContent = "Tentar reiniciar novamente";
    byId("update-detail").textContent = `Não foi possível aplicar: ${String(error)}`;
  }
});

await listen<string>("tools-install-progress", ({ payload }) => {
  byId("tool-detail").textContent = payload;
  byId<HTMLButtonElement>("install-tools").disabled = true;
});
await listen("tools-install-finished", async () => {
  byId<HTMLButtonElement>("install-tools").disabled = false;
  byId("tool-detail").textContent = "yt-dlp e FFmpeg instalados e validados.";
  byId("tools-status").textContent = "Dependências prontas";
  document.querySelector("footer")?.classList.remove("warning");
  showNotice("Ferramentas instaladas com sucesso.", "success");
});
await listen<string>("tools-install-error", ({ payload }) => {
  byId<HTMLButtonElement>("install-tools").disabled = false;
  byId("tool-detail").textContent = "A instalação não foi concluída.";
  showNotice(payload, "error");
});
byId<HTMLButtonElement>("install-tools").addEventListener("click", async () => {
  byId<HTMLButtonElement>("install-tools").disabled = true;
  const android = byId("platform").textContent === "android";
  byId("tool-detail").textContent = android ? "Atualizando yt-dlp…" : "Preparando instalação…";
  try { await invoke("install_managed_tools"); }
  catch (error) {
    byId<HTMLButtonElement>("install-tools").disabled = false;
    showNotice(String(error), "error");
    return;
  }
  if (android) {
    byId<HTMLButtonElement>("install-tools").disabled = false;
    byId("tool-detail").textContent = "yt-dlp atualizado.";
    showNotice("yt-dlp atualizado com sucesso.", "success");
  }
});

byId<HTMLButtonElement>("choose-folder").addEventListener("click", async () => {
  if (byId("platform").textContent === "android") {
    try {
      const selected = await invoke<DownloadLocation>("select_download_location");
      directory = selected.uri;
      byId("folder-label").textContent = selected.label;
      showNotice(`Downloads serão salvos em ${selected.label}.`, "success");
    } catch (error) {
      if (String(error).includes("cancelada")) return;
      showNotice(String(error), "error");
    }
    return;
  }
  const selected = await open({ directory: true, multiple: false, title: "Pasta de destino" });
  if (typeof selected === "string") {
    directory = selected;
    byId("folder-label").textContent = selected;
  }
});

await listen<Progress>("download-progress", ({ payload }) => {
  byId("progress-area").classList.remove("hidden");
  byId("status").textContent = "Baixando conteúdo";
  byId("percent").textContent = `${payload.percent.toFixed(1)}%`;
  byId<HTMLDivElement>("progress-fill").style.width = `${Math.max(0, Math.min(100, payload.percent))}%`;
  byId("speed").textContent = payload.speed;
  byId("eta").textContent = payload.eta ? `Restante: ${payload.eta}` : "";
});
await listen<string>("download-status", ({ payload }) => {
  if (payload.toLowerCase().includes("merg")) byId("status").textContent = "Mesclando áudio e vídeo…";
  else if (payload.toLowerCase().includes("extractaudio")) byId("status").textContent = "Convertendo áudio…";
});
await listen("download-finished", () => {
  busy = false;
  downloadButton.disabled = false;
  byId("status").textContent = "Download concluído";
  byId("percent").textContent = "100%";
  byId<HTMLDivElement>("progress-fill").style.width = "100%";
  showNotice("Arquivo salvo com sucesso.", "success");
});
await listen<string>("download-error", ({ payload }) => {
  busy = false;
  downloadButton.disabled = false;
  byId("status").textContent = "Download não concluído";
  showNotice(payload, "error");
});

downloadButton.addEventListener("click", async () => {
  if (busy) return;
  notice.className = "notice hidden";
  const mode = document.querySelector<HTMLInputElement>('input[name="mode"]:checked')!.value;
  const request = {
    url: byId<HTMLInputElement>("url").value.trim(),
    filename: byId<HTMLInputElement>("filename").value.trim(),
    directory,
    mode,
    videoQuality: byId<HTMLSelectElement>("video-quality").value,
    audioQuality: byId<HTMLSelectElement>("audio-quality").value,
  };
  busy = true;
  downloadButton.disabled = true;
  byId("progress-area").classList.remove("hidden");
  byId("status").textContent = "Iniciando download…";
  byId("percent").textContent = "0%";
  byId<HTMLDivElement>("progress-fill").style.width = "0%";
  try {
    await invoke("start_download", { request });
  } catch (error) {
    busy = false;
    downloadButton.disabled = false;
    showNotice(String(error), "error");
  }
});
