# Supreme Downloader

Aplicativo multiplataforma em Tauri v2 com interface em TypeScript e backend Rust. Mantém os três modos de `original.py` (vídeo, MP3 e vídeo com áudio), limite opcional de resolução, progresso e escolha do destino em desktop. O botão **Instalar / atualizar** baixa ferramentas para a pasta de dados do aplicativo, verifica os executáveis e o downloader passa a preferi-los. Se já houver ferramentas no `PATH`, elas continuam sendo usadas quando não houver cópia gerenciada.

## Plataformas

- **Windows:** instalação gerenciada para x64 e ARM64, com yt-dlp oficial e build estático de FFmpeg.
- **Arch Linux:** instalação gerenciada para x86_64 e aarch64; também reconhece ferramentas do sistema pelo `PATH`. O Arch ainda precisa das dependências nativas de desenvolvimento do Tauri.
- **Android:** a primeira integração nativa de download está em andamento pelo `youtubedl-android` 0.18.1 e pelo plugin Tauri local em `src-tauri/plugins/ytdlp`. O plugin já contém as chamadas de download e atualização e grava na pasta privada do app. A publicação em Downloads, serviço/notificação em segundo plano, compartilhamento de links e APK assinado ainda precisam ser implementados. SDK e NDK Android são necessários para gerar ou compilar `src-tauri/gen/android`.

As ferramentas são baixadas das publicações oficiais do [yt-dlp](https://github.com/yt-dlp/yt-dlp/releases) e de [FFmpeg Builds](https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases). A instalação automática precisa de conexão à internet e usa `curl` (no Windows, o curl incluído no sistema) e `tar` no Linux para extrair o pacote FFmpeg. O build Windows do FFmpeg é grande (aproximadamente 200 MB); o Linux também baixa um pacote de dezenas de MB.

O suporte a cookies do Opera GX/Chrome da versão Tkinter não foi migrado: cookies do navegador desktop não podem ser presumidos em outras plataformas, especialmente no Android. Conteúdo público continua usando o fluxo normal do yt-dlp.

## Atualizações automáticas

No desktop, o aplicativo consulta `latest.json` em Releases do GitHub ao iniciar. Quando existe uma versão nova, baixa o pacote assinado em segundo plano e apresenta **Reiniciar para atualizar**. A instalação é aplicada e o app reinicia; no Windows, o instalador de atualização pode encerrar o processo para concluir. O plugin oficial do updater não instala atualizações em Android.

Para publicar uma release, aumente a versão em `src-tauri/tauri.conf.json` e `package.json`, crie uma tag `vX.Y.Z` e envie a tag ao GitHub. O workflow `.github/workflows/release.yml` compila Linux e Windows, assina os artefatos e publica `latest.json`.

O updater exige assinatura criptográfica. A chave privada fica fora do repositório em `~/.tauri/SupremeDownloader.key`; nunca a versione. O endpoint já aponta para `GustaDaHora/SupremeDownloader`, e o secret `TAURI_SIGNING_PRIVATE_KEY` foi cadastrado nas Actions desse repositório. A chave não tem senha. Perder ou trocar a chave privada impede que instalações existentes aceitem futuras atualizações; mantenha uma cópia segura.

## Desenvolvimento

Requisitos: Node.js, npm e Rust. Para Tauri no Linux, instale também as dependências descritas no [guia oficial](https://v2.tauri.app/start/prerequisites/). Para Android, instale Android Studio, SDK/NDK e configure `JAVA_HOME` e `NDK_HOME` conforme o [guia de pré-requisitos](https://v2.tauri.app/start/prerequisites/#android).

```sh
npm install
npm run tauri dev
```

Build de desktop:

```sh
npm run tauri build
```

Build Android (em ambiente configurado com Android SDK/NDK):

```sh
npm run tauri android init
npm run tauri android dev
npm run tauri android build
```

O alvo Rust Android é `aarch64-linux-android`; instale-o com `rustup target add aarch64-linux-android`. O plugin Android depende de youtubedl-android sob GPL-3.0, então escolha uma licença compatível para o projeto antes de distribuir um APK.

Para criar os alvos Android a partir de uma instalação nova do Rust, siga a seção Android do guia oficial do Tauri v2. Builds Windows devem ser feitas em Windows; Arch Linux deve ser compilado em um ambiente Linux com WebKitGTK disponível.

## Contrato do backend

`tool_status` verifica ferramentas e diretório padrão. `start_download` valida URL/nome/caminho, inicia `yt-dlp` e emite `download-progress`, `download-status`, `download-finished` ou `download-error` para a janela. A UI restringe o acesso IPC aos comandos e ao seletor nativo de diretório.

## GitHub Releases e assinatura do updater

O updater consulta `GustaDaHora/SupremeDownloader`. O workflow `.github/workflows/release.yml` publica builds Windows/Linux e gera `latest.json` quando uma tag `v*` é enviada. O secret `TAURI_SIGNING_PRIVATE_KEY` já está configurado no GitHub Actions. A chave privada local está em `~/.tauri/SupremeDownloader.key`, sem senha. Guarde uma cópia segura e nunca a versione: perder ou trocar a chave impede instalações existentes de aceitar atualizações futuras.

## Pacote nativo para Arch Linux

O pacote `.pkg.tar.zst` precisa ser criado em Arch Linux, onde `makepkg` está disponível. Instale os pré-requisitos do Tauri para Arch, `base-devel`, Node.js/npm e Rust; então rode:

```sh
npm ci
npm run build:arch
```

O Tauri gera o pacote Pacman com o executável em `/usr/bin` e um arquivo `.desktop` para o menu de aplicativos. Instale o artefato gerado com `sudo pacman -U src-tauri/target/release/bundle/pacman/*.pkg.tar.zst`. A release do GitHub ainda publica `.deb`, `.rpm` e AppImage; publicar automaticamente o pacote Pacman requer uma etapa de build em runner Arch Linux.
