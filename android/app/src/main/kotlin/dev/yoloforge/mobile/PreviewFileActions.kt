package dev.yoloforge.mobile

import android.content.ClipData
import android.content.Intent
import androidx.core.content.FileProvider
import androidx.lifecycle.lifecycleScope
import java.io.File
import java.io.OutputStream
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.runInterruptible
import org.json.JSONObject

/** Downloads originals independently of the visible preview and grants read-only sharing. */
internal fun MainActivity.exportPreview(
    name: String,
    mime: String,
    share: Boolean,
    external: Boolean = false,
    write: (OutputStream) -> Unit,
) {
    lifecycleScope.launch {
        var file: File? = null
        try {
            val ready =
                runInterruptible(Dispatchers.IO) {
                    val root = File(cacheDir, "preview-exports").apply { mkdirs() }
                    // Retain shares long enough for receiving applications to read them.
                    root
                        .listFiles()
                        ?.filter { System.currentTimeMillis() - it.lastModified() > 86400000L }
                        ?.forEach { it.deleteRecursively() }
                    val folder =
                        File(root, java.util.UUID.randomUUID().toString()).apply { mkdirs() }
                    File(folder, ArchiveContent.safeName(name)).also {
                        file = it
                        it.outputStream().use(write)
                    }
                }
            if (external) {
                val uri =
                    FileProvider.getUriForFile(this@exportPreview, "$packageName.files", ready)
                startActivity(previewViewIntent(uri, mime))
            } else if (share) {
                val uri =
                    FileProvider.getUriForFile(this@exportPreview, "$packageName.files", ready)
                startActivity(
                    Intent.createChooser(
                        Intent(Intent.ACTION_SEND)
                            .setType(mime)
                            .putExtra(Intent.EXTRA_STREAM, uri)
                            .apply { clipData = ClipData.newRawUri(name, uri) }
                            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION),
                        getString(R.string.preview_share),
                    )
                )
            } else {
                vault.put("archive-export", JSONObject().put("preview_path", ready.path))
                launchDocument(
                    Intent(Intent.ACTION_CREATE_DOCUMENT)
                        .addCategory(Intent.CATEGORY_OPENABLE)
                        .setType(mime)
                        .putExtra(Intent.EXTRA_TITLE, ready.name),
                    12,
                )
            }
        } catch (cancelled: CancellationException) {
            file?.delete()
            throw cancelled
        } catch (_: android.content.ActivityNotFoundException) {
            file?.delete()
            message(getString(R.string.preview_no_handler))
        } catch (failure: Exception) {
            file?.delete()
            message(failure.message ?: "Datei konnte nicht geladen werden.")
        }
    }
}

internal fun previewViewIntent(uri: android.net.Uri, mime: String): Intent =
    Intent(Intent.ACTION_VIEW)
        .setDataAndType(uri, mime)
        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)

internal fun downloadWorkspaceFile(
    api: Api,
    source: String?,
    target: String,
    output: OutputStream,
    limit: Long = Long.MAX_VALUE,
) {
    var offset = 0L
    var version: String? = null
    var expectedBytes: Long? = null
    do {
        val reply =
            api.request(
                "POST",
                "/v1/commands/$source/file-preview",
                JSONObject().put("target", target).put("offset", offset).put("version", version),
            )
        require(reply.getString("status") == "download") {
            "Die Datei ist im Worktree nicht verfügbar."
        }
        val received = reply.getString("version")
        require(version == null || version == received) {
            "Die Datei wurde während des Downloads geändert."
        }
        val chunk = android.util.Base64.decode(reply.getString("data"), android.util.Base64.DEFAULT)
        val total = reply.getLong("bytes")
        require(total <= limit) {
            "Die Datei überschreitet das Vorschau-Budget (${limit / (1024 * 1024)} MiB)."
        }
        require(expectedBytes == null || expectedBytes == total) {
            "Die Datei wurde während des Downloads geändert."
        }
        require(
            chunk.size <= 512 * 1024 &&
                offset + chunk.size <= total &&
                (chunk.isNotEmpty() || offset == total)
        ) {
            "Ungültiger Dateiblock."
        }
        output.write(chunk)
        offset += chunk.size
        version = received
        expectedBytes = total
    } while (offset < total)
}
