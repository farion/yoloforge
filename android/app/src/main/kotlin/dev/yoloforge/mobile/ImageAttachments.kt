package dev.yoloforge.mobile

import android.content.Context
import java.util.concurrent.Callable
import org.json.JSONObject

/** Shared compact image presentation for drafts, questions and transcripts. */
internal object ImageAttachments {

    fun thumbnail(
        context: Context,
        descriptor: JSONObject,
        bytes: Callable<ByteArray>,
        open: () -> Unit,
    ): ImageThumbnailView =
        ImageThumbnailView(context, descriptor.optString("name", "Bild"), bytes, open)
}
