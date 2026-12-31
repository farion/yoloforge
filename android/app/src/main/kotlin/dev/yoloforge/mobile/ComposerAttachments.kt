package dev.yoloforge.mobile

import android.graphics.Bitmap
import android.util.Base64
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

@Composable
internal fun ComposerAttachments(
    images: List<ComposerAttachment>,
    files: List<ComposerAttachment>,
    editable: Boolean,
    preview: (Int) -> Unit,
    removeFile: (Int) -> Unit,
    transferring: Boolean = false,
) {
    Column(Modifier.fillMaxWidth()) {
        if (images.isNotEmpty()) {
            LazyRow(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                modifier = Modifier.padding(bottom = 6.dp),
            ) {
                items(images, key = { it.id }) { image ->
                    ComposerThumbnail(image, transferring) { preview(image.id) }
                }
            }
        }
        for (file in files) {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Text(file.name, Modifier.weight(1f), color = Color(FactoryStyle.MUTED))
                IconButton(onClick = { removeFile(file.id) }, enabled = editable) {
                    Icon(painterResource(R.drawable.ic_trash), "Datei entfernen: ${file.name}")
                }
            }
        }
    }
}

@Composable
private fun ComposerThumbnail(image: ComposerAttachment, transferring: Boolean, open: () -> Unit) {
    val size = with(LocalDensity.current) { 80.dp.roundToPx() }
    val loaded by
        produceState<Pair<Boolean, Bitmap?>>(false to null, image.data, size) {
            value =
                true to
                    withContext(Dispatchers.Default) { decodeComposerThumbnail(image.data, size) }
        }
    val bitmap = loaded.second
    val modifier =
        Modifier.size(80.dp)
            .background(Color(FactoryStyle.CELL))
            .clickable(onClick = open)
            .padding(4.dp)
    val description = "Bild vergrößern: ${image.name}"
    val loadingDescription =
        stringResource(if (transferring) R.string.prompt_transferring else R.string.image_loading)
    Box(modifier) {
        if (bitmap == null)
            Icon(painterResource(R.drawable.ic_paperclip), description, Modifier.fillMaxSize())
        else Image(bitmap.asImageBitmap(), description, Modifier.fillMaxSize())
        if (!loaded.first || transferring)
            LinearProgressIndicator(
                Modifier.fillMaxWidth().align(Alignment.BottomCenter).semantics {
                    contentDescription = loadingDescription
                },
                color = Color(FactoryStyle.BLUE),
            )
    }
}

private fun decodeComposerThumbnail(encoded: String, size: Int): Bitmap? {
    return try {
        val limit = 4 * 1024 * 1024
        if (encoded.length > limit * 4 / 3 + 4) return null
        val bytes = Base64.decode(encoded, Base64.DEFAULT)
        if (bytes.size > limit) return null
        ThumbnailDecoder.decode(bytes, size)
    } catch (_: IllegalArgumentException) {
        null
    }
}
