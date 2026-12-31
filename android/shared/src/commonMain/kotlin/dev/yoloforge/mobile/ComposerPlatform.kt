package dev.yoloforge.mobile

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.painter.Painter
import androidx.compose.ui.input.key.KeyEvent

data class ComposerDeliveryLabels(
    val action: String,
    val queue: String,
    val steer: String,
    val interrupt: String,
    val interruptNow: String,
)

interface ComposerPlatform<U> {
    @Composable fun Modifier.imagePaste(editable: Boolean, paste: (U) -> Unit): Modifier

    fun key(key: KeyEvent, answering: Boolean, submitOnEnter: Boolean): ComposerPolicy.KeyResult

    fun decodeThumbnail(bytes: ByteArray, size: Int): ImageBitmap?

    fun cachedThumbnail(encoded: String, size: Int): ImageBitmap? = null

    fun retainThumbnail(encoded: String, size: Int, bitmap: ImageBitmap) {}

    @Composable fun paperclip(): Painter

    @Composable fun trash(): Painter

    @Composable fun caret(): Painter

    @Composable fun loadingLabel(transferring: Boolean): String

    @Composable fun deliveryLabels(): ComposerDeliveryLabels
}
