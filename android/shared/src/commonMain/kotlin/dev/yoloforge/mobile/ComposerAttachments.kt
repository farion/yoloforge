package dev.yoloforge.mobile

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.yoloforge.mobile.resources.Res
import dev.yoloforge.mobile.resources.clipboard_jpeg
import dev.yoloforge.mobile.resources.clipboard_original
import kotlin.io.encoding.Base64
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.jetbrains.compose.resources.stringResource

@Composable
fun ComposerAttachments(
    platform: ComposerPlatform<*>,
    images: List<ComposerAttachment>,
    files: List<ComposerAttachment>,
    editable: Boolean,
    preview: (Int) -> Unit,
    removeFile: (Int) -> Unit,
    transferring: Boolean = false,
    selectOriginal: (Int, Boolean) -> Unit = { _, _ -> },
) {
    Column(Modifier.fillMaxWidth()) {
        if (images.isNotEmpty()) {
            LazyRow(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                modifier = Modifier.padding(bottom = 6.dp),
            ) {
                items(images, key = { it.id }) { image ->
                    var menu by remember(image.id) { mutableStateOf(false) }
                    Box {
                        ComposerThumbnail(
                            platform,
                            image,
                            transferring,
                            Modifier.size(80.dp),
                            longPress =
                                if (editable && image.originalSelected != null) {
                                    { menu = true }
                                } else null,
                        ) {
                            preview(image.id)
                        }
                        DropdownMenu(menu, { menu = false }) {
                            for ((original, label) in
                                listOf(
                                    false to stringResource(Res.string.clipboard_jpeg),
                                    true to stringResource(Res.string.clipboard_original),
                                )) {
                                DropdownMenuItem(
                                    text = { Text(label) },
                                    enabled = editable && image.originalSelected != original,
                                    onClick = {
                                        selectOriginal(image.id, original)
                                        menu = false
                                    },
                                )
                            }
                        }
                    }
                }
            }
        }
        for (file in files) {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Text(file.name, Modifier.weight(1f), color = Color(FactoryColors.MUTED))
                IconButton(onClick = { removeFile(file.id) }, enabled = editable) {
                    Icon(platform.trash(), "Datei entfernen: ${file.name}")
                }
            }
        }
    }
}

private val TranscriptPreviewMaxWidth = 600.dp

// Keep the preview slot stable while its pixels load, including during transcript rebuilds.
fun Modifier.transcriptPreviewSize(): Modifier =
    widthIn(max = TranscriptPreviewMaxWidth).fillMaxWidth().aspectRatio(1f)

fun transcriptPreviewSampleTarget(contentWidthPx: Int): Int = contentWidthPx.coerceIn(1, 512)

@Composable
fun SubmittedImagePreviews(
    platform: ComposerPlatform<*>,
    images: List<ComposerAttachment>,
    transferring: Boolean,
    preview: (Int) -> Unit,
) {
    if (images.isEmpty()) return
    Column(
        Modifier.fillMaxWidth().padding(bottom = 6.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        for (image in images) {
            ComposerThumbnail(
                platform,
                image,
                transferring,
                Modifier.transcriptPreviewSize(),
                true,
            ) {
                preview(image.id)
            }
        }
    }
}

@Composable
private fun ComposerThumbnail(
    platform: ComposerPlatform<*>,
    image: ComposerAttachment,
    transferring: Boolean,
    modifier: Modifier,
    transcript: Boolean = false,
    longPress: (() -> Unit)? = null,
    open: () -> Unit,
) {
    val size =
        with(LocalDensity.current) {
            if (transcript) transcriptPreviewSampleTarget(TranscriptPreviewMaxWidth.roundToPx())
            else 80.dp.roundToPx()
        }
    val cached = remember(platform, image.data, size) { platform.cachedThumbnail(image.data, size) }
    val loaded by
        produceState<Pair<Boolean, ImageBitmap?>>(false to null, platform, image.data, size) {
            value =
                true to
                    (cached
                        ?: withContext(Dispatchers.Default) {
                            composerThumbnailBytes(image.data)?.let {
                                platform.decodeThumbnail(it, size)?.also { bitmap ->
                                    platform.retainThumbnail(image.data, size, bitmap)
                                }
                            }
                        })
        }
    val bitmap = cached ?: loaded.second
    val description = "Bild vergrößern: ${image.name}"
    val loadingDescription = platform.loadingLabel(transferring)
    Box(
        modifier
            .background(Color(FactoryColors.CELL))
            .semantics { contentDescription = description }
            .then(
                if (longPress == null) Modifier.clickable(onClick = open)
                else Modifier.combinedClickable(onClick = open, onLongClick = longPress)
            )
            .padding(4.dp)
    ) {
        if (bitmap == null)
            Icon(platform.paperclip(), null, Modifier.size(72.dp).align(Alignment.Center))
        else Image(bitmap, null, Modifier.fillMaxSize())
        if ((bitmap == null && !loaded.first) || transferring)
            LinearProgressIndicator(
                Modifier.fillMaxWidth().align(Alignment.BottomCenter).semantics {
                    contentDescription = loadingDescription
                },
                color = Color(FactoryColors.BLUE),
            )
    }
}

internal fun composerThumbnailBytes(encoded: String): ByteArray? {
    return try {
        val limit = AttachmentImageLimits.BYTES
        if (encoded.length > limit * 4 / 3 + 4) return null
        val bytes = Base64.Mime.withPadding(Base64.PaddingOption.PRESENT_OPTIONAL).decode(encoded)
        if (bytes.size > limit) return null
        bytes
    } catch (_: IllegalArgumentException) {
        null
    }
}
