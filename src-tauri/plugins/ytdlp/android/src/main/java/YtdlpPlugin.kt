package com.supremedownloader.ytdlp

import android.app.Activity
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Channel
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import app.tauri.plugin.Invoke
import com.yausername.youtubedl_android.YoutubeDL
import com.yausername.youtubedl_android.YoutubeDLRequest
import com.yausername.ffmpeg.FFmpeg
import java.io.File
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

@InvokeArg
class DownloadArgs {
    lateinit var url: String
    lateinit var filename: String
    lateinit var directory: String
    lateinit var mode: String
    lateinit var videoQuality: String
    lateinit var audioQuality: String
    lateinit var onEvent: Channel
}

@TauriPlugin
class YtdlpPlugin(private val activity: Activity) : Plugin(activity) {
    private val executor = Executors.newSingleThreadExecutor()
    private val active = AtomicBoolean(false)

    @Command
    fun download(invoke: Invoke) {
        val args = invoke.parseArgs(DownloadArgs::class.java)
        if (!active.compareAndSet(false, true)) {
            invoke.reject("Já existe um download em andamento.")
            return
        }
        executor.execute {
            try {
                YoutubeDL.getInstance().init(activity.applicationContext)
                FFmpeg.getInstance().init(activity.applicationContext)
                val directory = File(args.directory)
                if (!directory.exists() && !directory.mkdirs()) {
                    throw IllegalStateException("Não foi possível criar a pasta de destino.")
                }
                val request = YoutubeDLRequest(args.url)
                request.addOption("--no-playlist")
                request.addOption("--newline")
                request.addOption("--retries", "10")
                request.addOption("--fragment-retries", "10")
                request.addOption("-o", File(directory, "${args.filename}.%(ext)s").absolutePath)
                when (args.mode) {
                    "audio" -> {
                        request.addOption("-f", "bestaudio/best")
                        request.addOption("-x")
                        request.addOption("--audio-format", "mp3")
                        request.addOption("--audio-quality", args.audioQuality.ifBlank { "320" })
                    }
                    "video" -> {
                        val height = args.videoQuality.takeIf { it.isNotBlank() }?.let { "[height<=$it]" } ?: ""
                        request.addOption("-f", "bv*[vcodec^=avc1]$height/bestvideo$height")
                    }
                    else -> {
                        val height = args.videoQuality.takeIf { it.isNotBlank() }?.let { "[height<=$it]" } ?: ""
                        request.addOption("-f", "bv*[vcodec^=avc1]$height+ba[ext=m4a]/b[ext=mp4]$height")
                        request.addOption("--merge-output-format", "mp4")
                    }
                }
                YoutubeDL.getInstance().execute(request, "download") { percent, eta, line ->
                    val event = JSObject()
                    event.put("percent", percent)
                    event.put("eta", eta)
                    event.put("line", line)
                    args.onEvent.send(event)
                }
                invoke.resolve()
            } catch (error: Exception) {
                invoke.reject(error.message ?: "Falha no download")
            } finally {
                active.set(false)
            }
        }
    }

    @Command
    fun update(invoke: Invoke) {
        executor.execute {
            try {
                YoutubeDL.getInstance().init(activity.applicationContext)
                YoutubeDL.getInstance().updateYoutubeDL(activity.applicationContext, YoutubeDL.UpdateChannel.STABLE)
                invoke.resolve()
            } catch (error: Exception) {
                invoke.reject(error.message ?: "Falha ao atualizar yt-dlp")
            }
        }
    }
}
