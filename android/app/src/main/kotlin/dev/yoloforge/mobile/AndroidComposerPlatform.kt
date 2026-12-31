package dev.yoloforge.mobile

import android.net.Uri
import android.util.LruCache
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.content.ReceiveContentListener
import androidx.compose.foundation.content.TransferableContent
import androidx.compose.foundation.content.contentReceiver
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.input.key.KeyEvent
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource

internal object AndroidComposerPlatform : ComposerPlatform<Uri> {
    private val thumbnails =
        object : LruCache<Pair<String, Int>, ImageBitmap>(16 * 1024 * 1024) {
            override fun sizeOf(key: Pair<String, Int>, value: ImageBitmap): Int =
                2 * key.first.length + 4 * value.width * value.height
        }

    override fun cachedThumbnail(encoded: String, size: Int): ImageBitmap? =
        thumbnails.get(encoded to size)

    override fun retainThumbnail(encoded: String, size: Int, bitmap: ImageBitmap) {
        thumbnails.put(encoded to size, bitmap)
    }

    @OptIn(ExperimentalFoundationApi::class)
    @Composable
    override fun Modifier.imagePaste(editable: Boolean, paste: (Uri) -> Unit): Modifier {
        val pasteNow by rememberUpdatedState(paste)
        val editableNow by rememberUpdatedState(editable)
        val receiver = remember {
            object : ReceiveContentListener {
                override fun onReceive(
                    transferableContent: TransferableContent
                ): TransferableContent? {
                    if (!editableNow) return transferableContent
                    val data = transferableContent.clipEntry.clipData
                    if (
                        !ComposerPolicy.acceptsImages(
                            data.description.hasMimeType("image/*"),
                            (0 until data.itemCount).map { data.getItemAt(it).uri != null },
                        )
                    )
                        return transferableContent
                    for (i in 0 until data.itemCount) pasteNow(data.getItemAt(i).uri)
                    return null
                }
            }
        }
        return contentReceiver(receiver)
    }

    override fun key(
        key: KeyEvent,
        answering: Boolean,
        submitOnEnter: Boolean,
    ): ComposerPolicy.KeyResult {
        val event = key.nativeKeyEvent
        return ComposerPolicy.key(
            event.keyCode == android.view.KeyEvent.KEYCODE_ENTER,
            event.isCtrlPressed,
            event.isAltPressed,
            event.isShiftPressed,
            event.isMetaPressed,
            event.action == android.view.KeyEvent.ACTION_DOWN,
            event.repeatCount,
            answering,
            submitOnEnter,
        )
    }

    override fun decodeThumbnail(bytes: ByteArray, size: Int) =
        ThumbnailDecoder.decode(bytes, size)?.asImageBitmap()

    @Composable override fun paperclip() = painterResource(R.drawable.ic_paperclip)

    @Composable override fun trash() = painterResource(R.drawable.ic_trash)

    @Composable override fun caret() = painterResource(R.drawable.ic_caret_down)

    @Composable
    override fun loadingLabel(transferring: Boolean) =
        stringResource(if (transferring) R.string.prompt_transferring else R.string.image_loading)

    @Composable
    override fun deliveryLabels() =
        ComposerDeliveryLabels(
            stringResource(R.string.prompt_delivery_action),
            stringResource(R.string.prompt_delivery_queue),
            stringResource(R.string.prompt_delivery_steer),
            stringResource(R.string.prompt_delivery_interrupt),
            stringResource(R.string.prompt_delivery_interrupt_now),
        )
}
