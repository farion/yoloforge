package dev.yoloforge.mobile

import android.content.DialogInterface
import android.content.Intent
import android.net.Uri
import android.widget.LinearLayout
import androidx.lifecycle.lifecycleScope
import java.io.File
import java.util.concurrent.Callable
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import org.json.JSONObject

internal fun MainActivity.previewArchiveImage(descriptor: JSONObject) {
    previewImage(descriptor, false)
}

internal fun MainActivity.archiveThumbnail(target: LinearLayout, descriptor: JSONObject) {
    val image =
        ImageThumbnailView(
                this,
                descriptor.optString("name", "Bild"),
                { previewArchiveImage(descriptor) },
                Callable {
                    if (descriptor.optString("status") == "stored_blob")
                        PreviewBitmapSource.Stored(
                            ArchiveBlobs.download(api(), descriptor, cacheDir)
                        )
                    else PreviewBitmapSource.Inline(ArchiveContent.bytes(descriptor))
                },
            )
            .apply {
                val digest = descriptor.optString("sha256")
                if (digest.isNotEmpty()) {
                    sharedRequest = transcriptThumbnails.request(digest, dp(80))
                }
            }
    target.addView(image, LinearLayout.LayoutParams(dp(80), dp(80)))
}

internal fun MainActivity.previewImage(
    descriptor: JSONObject,
    promptAttachment: Boolean,
    remove: (() -> Unit)? = null,
) {
    if (archiveImageDialog != null) return
    val started = generation
    fun action(share: Boolean, external: Boolean = false) {
        exportPreview(
            descriptor.optString("name", "Bild"),
            descriptor.optString("mime", "application/octet-stream"),
            share,
            external,
        ) { output ->
            if (promptAttachment) output.write(promptImageBytes(descriptor))
            else if (descriptor.optString("status") == "stored_blob") {
                val file = ArchiveBlobs.download(api(), descriptor, cacheDir)
                try {
                    file.inputStream().use { it.copyTo(output) }
                } finally {
                    file.delete()
                }
            } else output.write(ArchiveContent.bytes(descriptor))
        }
    }
    val dialog =
        ImagePreviewDialog(
            this,
            descriptor.optString("name", "Bild"),
            remove,
            { action(false) },
            { action(true) },
            { action(false, true) },
        )
    var read: Job? = null
    archiveImageDialog = dialog
    dialog.setOnDismissListener(
        DialogInterface.OnDismissListener setOnDismissListener@{ d ->
            archiveImageDialog = null
            read?.cancel()
            if (!foreground || isDestroyed()) return@setOnDismissListener
            if (eventUpdates.dirty) scheduleEventRefresh(250)
            if (liveConversation != null) liveConversation!!.request(false)
        }
    )
    dialog.show()
    val cache = cacheDir
    read =
        lifecycleScope.launch {
            try {
                val client =
                    if (!promptAttachment && descriptor.optString("status") == "stored_blob") api()
                    else null
                ImagePreviewRepository(cache) {
                        if (promptAttachment)
                            PreviewBitmapSource.Inline(promptImageBytes(descriptor))
                        else if (client != null) {
                            PreviewBitmapSource.Stored(
                                ArchiveBlobs.download(client, descriptor, cache)
                            )
                        } else PreviewBitmapSource.Inline(ArchiveContent.bytes(descriptor))
                    }
                    .load { image ->
                        if (archiveImageDialog !== dialog || generation != started) false
                        else {
                            dialog.showImage(image)
                            true
                        }
                    }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (e: Exception) {
                if (archiveImageDialog === dialog) {
                    dialog.showFailure()
                }
            }
        }
}

internal fun MainActivity.chooseArchiveFile(file: JSONObject) {
    if (file.optString("status") != "stored_blob") {
        exportPreview(file.optString("name"), "application/octet-stream", false) {
            it.write(ArchiveContent.bytes(file))
        }
        return
    }
    try {
        ArchiveBlobs.validate(file)
        vault.put(
            "archive-export",
            JSONObject()
                .put("base", api().base)
                .put("file", file)
                .put("export_id", java.util.UUID.randomUUID().toString()),
        )
        launchDocument(
            Intent(Intent.ACTION_CREATE_DOCUMENT)
                .addCategory(Intent.CATEGORY_OPENABLE)
                .setType("application/octet-stream")
                .putExtra(Intent.EXTRA_TITLE, ArchiveContent.safeName(file.optString("name"))),
            12,
        )
    } catch (e: Exception) {
        message(e.message)
    }
}

internal fun MainActivity.exportArchiveFile(uri: Uri) {
    try {
        val pending = vault.get("archive-export")
        if (pending == null) throw Exception("Kein Anhang zum Export gespeichert")
        if (pending.has("preview_path")) {
            val file = File(pending.getString("preview_path")).canonicalFile
            require(
                file.toPath().startsWith(File(cacheDir, "preview-exports").canonicalFile.toPath())
            )
            val resolver = applicationContext.contentResolver
            androidx.lifecycle.ViewModelProvider(this)[LogExportState::class.java].saveBinary({
                resolver.openOutputStream(uri, "wt")
            }) { output ->
                try {
                    file.inputStream().use { it.copyTo(output) }
                } finally {
                    file.delete()
                }
            }
            vault.put("archive-export", null)
            return
        }
        if (pending.optString("export_id").isEmpty()) {
            pending.put("export_id", java.util.UUID.randomUUID().toString())
            vault.put("archive-export", pending)
        }
        val client = api()
        val cache = cacheDir
        val resolver = applicationContext.contentResolver
        androidx.lifecycle
            .ViewModelProvider(this)[LogExportState::class.java]
            .saveArchive(
                ArchiveExportRepository(
                    vault,
                    client.base,
                    pending,
                    { ArchiveBlobs.download(client, it, cache) },
                    { resolver.openOutputStream(uri, "wt") },
                )
            )
    } catch (failure: Exception) {
        message(failure.message)
    }
}
