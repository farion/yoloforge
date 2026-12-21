package dev.yoloforge.mobile

import android.graphics.Bitmap
import android.util.Base64
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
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
) {
    Column(Modifier.fillMaxWidth()) {
        if (images.isNotEmpty()) {
            LazyRow(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.padding(bottom = 6.dp)) {
                items(images, key = { it.id }) { image -> ComposerThumbnail(image) { preview(image.id) } }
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
private fun ComposerThumbnail(image: ComposerAttachment, open: () -> Unit) {
    val size = with(LocalDensity.current) { 80.dp.roundToPx() }
    val bitmap by produceState<Bitmap?>(null, image.data, size) {
        value = withContext(Dispatchers.Default) { decodeComposerThumbnail(image.data, size) }
    }
    val modifier = Modifier.size(80.dp).background(Color(FactoryStyle.CELL)).clickable(onClick = open).padding(4.dp)
    val description = "Bild vergrößern: ${image.name}"
    if (bitmap == null) Icon(painterResource(R.drawable.ic_paperclip), description, modifier)
    else Image(requireNotNull(bitmap).asImageBitmap(), description, modifier)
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
