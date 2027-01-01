package dev.yoloforge.mobile

import android.content.Context
import java.util.concurrent.Callable
import org.json.JSONObject

/** Shared image presentation for inline archive and prompt attachments. */
internal object ImageAttachments {

    fun archiveThumbnail(
        context: Context,
        file: JSONObject,
        preview: (JSONObject) -> Unit,
    ): ImageThumbnailView =
        thumbnail(context, file, { ArchiveContent.bytes(file) }, { preview(file) })

    fun thumbnail(
        context: Context,
        descriptor: JSONObject,
        bytes: Callable<ByteArray>,
        open: () -> Unit,
    ): ImageThumbnailView =
        ImageThumbnailView(
            context,
            descriptor.optString("name", "Bild"),
            bytes,
            open,
            descriptor.optString("sha256"),
        )
}
