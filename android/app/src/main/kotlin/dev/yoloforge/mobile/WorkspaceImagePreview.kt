package dev.yoloforge.mobile

import androidx.lifecycle.lifecycleScope
import java.io.File
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

internal object WorkspaceImagePolicy {
    const val MAX_BYTES = 256L * 1024 * 1024

    fun supports(mime: String): Boolean =
        mime in setOf("image/png", "image/jpeg", "image/gif", "image/webp")
}

/** Reuse the versioned original-file transport, never the Runner's resized thumbnail. */
internal fun MainActivity.previewWorkspaceImage(
    source: String?,
    target: String,
    name: String,
    export: (Boolean) -> Unit,
    external: () -> Unit,
) {
    val client =
        try {
            api()
        } catch (_: Exception) {
            toast(getString(R.string.open_code_file_failed))
            return
        }
    val started = generation
    val cache = cacheDir
    val opened = ImagePreviewDialog(this, name, null, { export(false) }, { export(true) }, external)
    archiveImageDialog?.dismiss()
    archiveImageDialog = opened
    var loading: Job? = null
    opened.setOnDismissListener {
        if (archiveImageDialog === opened) archiveImageDialog = null
        loading?.cancel()
    }
    opened.show()
    loading =
        lifecycleScope.launch {
            try {
                ImagePreviewRepository(cache) {
                        val file = File.createTempFile("workspace-image-", ".image", cache)
                        try {
                            file.outputStream().buffered().use {
                                downloadWorkspaceFile(
                                    client,
                                    source,
                                    target,
                                    it,
                                    WorkspaceImagePolicy.MAX_BYTES,
                                )
                            }
                            PreviewBitmapSource.Stored(file)
                        } catch (failure: Throwable) {
                            file.delete()
                            throw failure
                        }
                    }
                    .load { image ->
                        if (!opened.isShowing || generation != started) false
                        else {
                            opened.showImage(image)
                            true
                        }
                    }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                if (opened.isShowing) opened.showFailure()
            }
        }
}
