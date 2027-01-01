package com.supremedownloader.ytdlp

import android.app.Activity
import android.Manifest
import android.content.ContentValues
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.DocumentsContract
import android.provider.MediaStore
import androidx.activity.result.ActivityResult
import app.tauri.PermissionState
import app.tauri.annotation.ActivityCallback
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.Permission
import app.tauri.annotation.PermissionCallback
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Channel
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import app.tauri.plugin.Invoke
import com.yausername.youtubedl_android.YoutubeDL
import com.yausername.youtubedl_android.YoutubeDLRequest
import com.yausername.ffmpeg.FFmpeg
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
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

@TauriPlugin(permissions = [Permission(alias = "legacyStorage", strings = [Manifest.permission.WRITE_EXTERNAL_STORAGE])])
class YtdlpPlugin(private val activity: Activity) : Plugin(activity) {
    private val executor = Executors.newSingleThreadExecutor()
    private val active = AtomicBoolean(false)
    private val preferences by lazy { activity.getSharedPreferences("supreme-downloader", Activity.MODE_PRIVATE) }

    @Command
    fun getDownloadLocation(invoke: Invoke) {
        val uri = preferences.getString("downloadLocationUri", null)
        invoke.resolve(locationResult(uri))
    }

    @Command
    fun selectDownloadLocation(invoke: Invoke) {
        val intent = Intent(Intent.ACTION_OPEN_DOCUMENT_TREE)
        startActivityForResult(invoke, intent, "onDownloadLocationSelected")
    }

    @ActivityCallback
    private fun onDownloadLocationSelected(invoke: Invoke, result: ActivityResult) {
        if (result.resultCode != Activity.RESULT_OK) {
            invoke.reject("Seleção de pasta cancelada.")
            return
        }
        val uri = result.data?.data
        if (uri == null) {
            invoke.reject("O Android não retornou uma pasta válida.")
            return
        }
        val grantFlags = result.data?.flags?.and(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
            ?: (Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
        try {
            activity.contentResolver.takePersistableUriPermission(uri, grantFlags)
        } catch (error: SecurityException) {
            invoke.reject("Não foi possível manter o acesso à pasta escolhida.")
            return
        }
        preferences.edit().putString("downloadLocationUri", uri.toString()).apply()
        invoke.resolve(locationResult(uri.toString()))
    }

    private fun locationResult(uri: String?): JSObject {
        val result = JSObject()
        if (uri == null) {
            result.put("uri", "downloads")
            result.put("label", "Downloads")
            return result
        }
        val label = runCatching {
            DocumentsContract.getTreeDocumentId(Uri.parse(uri)).substringAfter(':').ifBlank { "Pasta escolhida" }
        }.getOrDefault("Pasta escolhida")
        result.put("uri", uri)
        result.put("label", label)
        return result
    }

    @Command
    fun download(invoke: Invoke) {
        val args = invoke.parseArgs(DownloadArgs::class.java)
        if (Build.VERSION.SDK_INT <= Build.VERSION_CODES.P && args.directory == "downloads" &&
            getPermissionState("legacyStorage") != PermissionState.GRANTED) {
            requestPermissionForAlias("legacyStorage", invoke, "onLegacyStoragePermissionResult")
            return
        }
        beginDownload(invoke, args)
    }

    @PermissionCallback
    private fun onLegacyStoragePermissionResult(invoke: Invoke) {
        if (getPermissionState("legacyStorage") != PermissionState.GRANTED) {
            invoke.reject("A permissão de armazenamento é necessária para salvar em Downloads.")
            return
        }
        beginDownload(invoke, invoke.parseArgs(DownloadArgs::class.java))
    }

    private fun beginDownload(invoke: Invoke, args: DownloadArgs) {
        if (!active.compareAndSet(false, true)) {
            invoke.reject("Já existe um download em andamento.")
            return
        }
        executor.execute {
            try {
                YoutubeDL.getInstance().init(activity.applicationContext)
                FFmpeg.getInstance().init(activity.applicationContext)
                val stagingDirectory = File(activity.cacheDir, "download-staging")
                if (!stagingDirectory.exists() && !stagingDirectory.mkdirs()) {
                    throw IllegalStateException("Não foi possível criar a pasta de destino.")
                }
                stagingDirectory.listFiles()?.forEach { it.delete() }
                val request = YoutubeDLRequest(args.url)
                request.addOption("--no-playlist")
                request.addOption("--newline")
                request.addOption("--retries", "10")
                request.addOption("--fragment-retries", "10")
                request.addOption("-o", File(stagingDirectory, "${args.filename}.%(ext)s").absolutePath)
                request.addOption("--print", "after_move:SUPREME_DOWNLOAD_FILE:%(filepath)s")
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
                val response = YoutubeDL.getInstance().execute(request, "download") { percent, eta, line ->
                    val event = JSObject()
                    event.put("percent", percent)
                    event.put("eta", eta)
                    event.put("line", line)
                    args.onEvent.send(event)
                }
                val outputPath = response.out.lineSequence()
                    .firstOrNull { it.startsWith("SUPREME_DOWNLOAD_FILE:") }
                    ?.removePrefix("SUPREME_DOWNLOAD_FILE:")
                    ?: throw IllegalStateException("yt-dlp não retornou o caminho do arquivo baixado.")
                val downloadedFile = File(outputPath)
                if (!downloadedFile.isFile) {
                    throw IllegalStateException("O arquivo baixado não foi encontrado.")
                }
                if (args.directory == "downloads") {
                    publishToDownloads(downloadedFile)
                } else {
                    publishToFolder(downloadedFile, Uri.parse(args.directory))
                }
                downloadedFile.delete()
                invoke.resolve()
            } catch (error: Exception) {
                invoke.reject(error.message ?: "Falha no download")
            } finally {
                active.set(false)
            }
        }
    }

    private fun publishToDownloads(source: File) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) {
            val downloads = Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS)
            if (!downloads.exists() && !downloads.mkdirs()) {
                throw IllegalStateException("Não foi possível criar a pasta Downloads.")
            }
            source.copyTo(File(downloads, source.name), overwrite = true)
            return
        }

        val values = ContentValues().apply {
            put(MediaStore.Downloads.DISPLAY_NAME, source.name)
            put(MediaStore.Downloads.MIME_TYPE, mimeType(source.name))
            put(MediaStore.Downloads.RELATIVE_PATH, Environment.DIRECTORY_DOWNLOADS)
            put(MediaStore.Downloads.IS_PENDING, 1)
        }
        val resolver = activity.contentResolver
        val uri = resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values)
            ?: throw IllegalStateException("Não foi possível criar o arquivo em Downloads.")
        try {
            resolver.openOutputStream(uri, "w")?.use { output ->
                FileInputStream(source).use { input -> input.copyTo(output) }
            } ?: throw IllegalStateException("Não foi possível gravar o arquivo em Downloads.")
            values.clear()
            values.put(MediaStore.Downloads.IS_PENDING, 0)
            resolver.update(uri, values, null, null)
        } catch (error: Exception) {
            resolver.delete(uri, null, null)
            throw error
        }
    }

    private fun publishToFolder(source: File, treeUri: Uri) {
        val resolver = activity.contentResolver
        val documentUri = DocumentsContract.buildDocumentUriUsingTree(
            treeUri,
            DocumentsContract.getTreeDocumentId(treeUri)
        )
        val destination = DocumentsContract.createDocument(
            resolver,
            documentUri,
            mimeType(source.name),
            source.name
        ) ?: throw IllegalStateException("Não foi possível criar o arquivo na pasta escolhida.")
        try {
            resolver.openOutputStream(destination, "w")?.use { output ->
                FileInputStream(source).use { input -> input.copyTo(output) }
            } ?: throw IllegalStateException("Não foi possível gravar na pasta escolhida.")
        } catch (error: Exception) {
            DocumentsContract.deleteDocument(resolver, destination)
            throw error
        }
    }

    private fun mimeType(filename: String): String = when (filename.substringAfterLast('.', "").lowercase()) {
        "mp3" -> "audio/mpeg"
        "m4a" -> "audio/mp4"
        "mp4" -> "video/mp4"
        "webm" -> "video/webm"
        "mkv" -> "video/x-matroska"
        else -> "application/octet-stream"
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
