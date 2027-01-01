SupremeDownloader: plano da versão Android
Plano técnico para · 30/12/2026
Objetivo e escopo
Gerar um APK no mesmo repositório, sem quebrar o desktop. O motor será a biblioteca youtubedl-android 0.18.1 (Python, yt-dlp, FFmpeg e QuickJS), chamada por um plugin Tauri em Kotlin. A interface atual é reaproveitada.
Na primeira versão: arm64-v8a, vídeo MP4 e áudio MP3, progresso, mensagem de erro, atualização do yt-dlp e arquivo salvo em Downloads.
Fica para depois: outras arquiteturas, modo de vídeo sem áudio, fila de downloads e Play Store.
Licença: a biblioteca é GPL-3.0. Antes de distribuir o APK, licencie o projeto de forma compatível.
Arquitetura
main.ts (compartilhado)
   │ invoke / listen (mesmos nomes)
lib.rs
   ├── desktop.rs  → yt-dlp e FFmpeg como processos
   └── android.rs  → tauri-plugin-ytdlp → YtdlpPlugin.kt → youtubedl-android
Comando atual	No Android
tool_status	Informa se o motor inicializou e devolve platform: "android"
install_managed_tools	Atualiza o yt-dlp. O FFmpeg já vem no APK
start_download	Chama o plugin
log_frontend	Sem mudança
export_debug_log	Salva ou compartilha o log pelo Android
Os eventos download-progress, download-status, download-finished e download-error mantêm nomes e formato.
Fase 0: preparação
1.  Aplique o patch das correções, teste no desktop e faça o commit.
2.  Instale o APK de exemplo da biblioteca no celular, atualize o yt-dlp e baixe seus links habituais.
3.  Instale o Android Studio (SDK, Platform Tools, NDK) e configure JAVA_HOME, ANDROID_HOME e NDK_HOME.
4.  Rode rustup target add aarch64-linux-android.
5.  Crie a branch android.
Critério de saída: o APK de exemplo baixa um vídeo no seu aparelho. Se não baixar, reavalie a biblioteca antes de seguir.
Fase 1: separar o desktop
1.  Mova para desktop.rs a instalação das ferramentas e a execução do yt-dlp.
2.  No Cargo.toml, deixe reqwest, tar, xz2, updater e process só em cfg(not(target_os = "android")). O zip continua só no Windows.
3.  Registre os plugins de updater e process em lib.rs apenas no desktop.
4.  Separe as permissões em capabilities/desktop.json e capabilities/mobile.json, com o campo platforms.
5.  Rode npm run tauri android init e depois npm run tauri android dev.
Critério de saída: o desktop funciona como antes e a interface abre no celular.
Fase 2: prova de conceito do plugin
Crie o plugin com npm run tauri plugin new ytdlp -- --android, dentro de src-tauri/plugins/.
No Gradle do plugin:
dependencies {
    implementation("io.github.junkfood02.youtubedl-android:library:0.18.1")
    implementation("io.github.junkfood02.youtubedl-android:ffmpeg:0.18.1")
}
No app Android, habilite android:extractNativeLibs="true", use jniLibs.useLegacyPackaging = true e limite a ABI a arm64-v8a.
Esqueleto do plugin (ponto de partida, ainda não compilado):
@InvokeArg
class DownloadArgs {
    lateinit var url: String
    lateinit var onEvent: Channel
}

@TauriPlugin
class YtdlpPlugin(private val activity: Activity) : Plugin(activity) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    @Command
    fun download(invoke: Invoke) {
        val args = invoke.parseArgs(DownloadArgs::class.java)
        scope.launch {
            try {
                YoutubeDL.getInstance().init(activity.applicationContext)
                FFmpeg.getInstance().init(activity.applicationContext)
                val dir = activity.getExternalFilesDir(null)!!
                val request = YoutubeDLRequest(args.url)
                request.addOption("-o", "${dir.absolutePath}/%(title).100B.%(ext)s")
                YoutubeDL.getInstance().execute(request, "download") { percent, eta, _ ->
                    args.onEvent.send(JSObject().apply {
                        put("percent", percent)
                        put("eta", eta)
                    })
                }
                invoke.resolve()
            } catch (e: Exception) {
                invoke.reject(e.message ?: "Falha no download")
            }
        }
    }
}
No Rust, android.rs cria um tauri::ipc::Channel, chama run_mobile_plugin em uma thread separada e repassa cada mensagem como download-progress. O resultado vira download-finished ou download-error.
Critério de saída: um download completo, com progresso, em um build de debug e em um de release. No release, adicione regras ProGuard (-keep class com.yausername.** { *; }) se a minificação quebrar a biblioteca.
Fase 3: funções do app
1.  Vídeo: prefira H.264 com áudio AAC e junte sem recodificar: -f "bv*[vcodec^=avc1][height<=1080]+ba[ext=m4a]/b[ext=mp4]" e --merge-output-format mp4. A altura segue a qualidade escolhida.
2.  Áudio: -x --audio-format mp3 --audio-quality com o valor da interface.
3.  Nome do arquivo: reaproveite sanitize_filename do Rust.
4.  Atualização: ligue install_managed_tools a YoutubeDL.getInstance().updateYoutubeDL(context, YoutubeDL.UpdateChannel.STABLE).
5.  Cancelamento: botão que chama destroyProcessById("download").
6.  Um download por vez: recuse um segundo pedido enquanto houver outro ativo.
Critério de saída: os dois modos funcionam e um link inválido mostra o erro real.
Fase 4: integração com o Android
1.  Baixe na pasta privada do app e copie o resultado para Downloads com MediaStore. Apague o temporário. Trate o Android 9 ou anterior à parte, pois exige permissão de armazenamento.
2.  Esconda o seletor de pasta no Android.
3.  Mova o download para um serviço em primeiro plano do tipo dataSync, com notificação e permissão de notificações no Android 13 ou mais novo.
4.  Aceite links pelo menu Compartilhar, com um intent-filter para ACTION_SEND de text/plain.
5.  Ajuste o layout para telas estreitas e áreas seguras.
Critério de saída: o download termina com a tela apagada e o arquivo aparece em Downloads.
Fase 5: release
1.  Crie uma keystore, guarde uma cópia segura e coloque-a nos secrets do GitHub. Perder a chave impede atualizar o app instalado.
2.  Adicione ao release.yml um job com JDK, SDK e NDK que rode npm run tauri android build -- --apk --target aarch64.
3.  Anexe o APK assinado à release da tag.
4.  No app, avise quando houver release nova e abra o link de download.
5.  Verifique as regras de cadastro de desenvolvedor do Google vigentes no Brasil antes de distribuir.
Testes antes de publicar
Caso	Resultado esperado
Instalação limpa	O app abre e o motor inicializa
Vídeo curto em MP4	Toca na galeria, com áudio
Só áudio	MP3 em Downloads
Título com acentos e emojis	Arquivo salvo corretamente
Link inválido	Mensagem de erro clara
Sem internet no meio	Erro, sem travar, e nova tentativa funciona
Tela apagada ou app minimizado	Download continua
Atualizar o yt-dlp	Versão nova continua após reiniciar
Instalar APK novo por cima	Atualiza sem desinstalar
Riscos
Risco	O que fazer
Biblioteca em pré-lançamento ou sem manutenção	Fixar a versão e isolar tudo no plugin, para poder trocar
Sites mudam e o download para	Atualizar o yt-dlp pelo app
APK grande	Gerar só arm64-v8a
Conversão lenta	Evitar recodificar vídeo
Ordem dos commits
1.  Correções do desktop.
2.  Separação desktop.rs e android.rs.
3.  Projeto Android gerado.
4.  Plugin com download mínimo.
5.  Modos, erros e atualização.
6.  MediaStore, serviço e Compartilhar.
7.  Assinatura e workflow.