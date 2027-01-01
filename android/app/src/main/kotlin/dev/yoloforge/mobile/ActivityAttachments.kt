package dev.yoloforge.mobile

import android.content.Intent
import android.net.Uri
import android.view.View
import android.widget.LinearLayout
import androidx.lifecycle.lifecycleScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject

internal fun MainActivity.launchDocument(intent: Intent, request: Int) {
    documents.launch(intent, request)
}

internal fun MainActivity.addImage(uri: Uri) {
    try {
        appendAttachment(uri, images, promptFiles)
        updateIntentAttachments()
        saveDraft()
        prompt?.requestFocus()
    } catch (failure: Exception) {
        message(failure.message)
    }
}

internal fun MainActivity.pasteClipboardImage(
    uri: Uri,
    target: MutableList<JSONObject>,
    preparing: (Boolean) -> Unit = {},
    accept: () -> Boolean = { true },
    changed: () -> Unit,
) {
    preparing(true)
    lifecycleScope.launch {
        try {
            val image = withContext(Dispatchers.IO) { ClipboardImages.read(contentResolver, uri) }
            if (!accept()) return@launch
            AttachmentImageLimits.validateCount(target.size)
            AttachmentImageLimits.validateTotal(
                target.sumOf { android.util.Base64.decode(it.getString("data"), 0).size.toLong() } +
                    android.util.Base64.decode(image.getString("data"), 0).size
            )
            target.add(image)
            changed()
        } catch (failure: Exception) {
            if (failure is kotlinx.coroutines.CancellationException) throw failure
            message(
                if (failure is ClipboardImageFailure) getString(failure.text) else failure.message
            )
        } finally {
            preparing(false)
        }
    }
}

internal fun MainActivity.pickAttachment(request: Int) {
    launchDocument(
        Intent(Intent.ACTION_OPEN_DOCUMENT).setType("*/*").addCategory(Intent.CATEGORY_OPENABLE),
        request,
    )
}

internal fun MainActivity.pickQuestionImage(target: (Uri) -> Unit) {
    documents.pickQuestionImage(target)
}

internal fun MainActivity.questionImagesSupported(question: JSONObject): Boolean {
    val id = IntentFlow.field(question.optJSONObject("external"), "external_id")
    return intentFlow().supports("question-answer-images-v1") &&
        !id.startsWith("intent-clarification-") &&
        !id.startsWith("routing-clarification-")
}

internal fun MainActivity.renderQuestionImages(
    view: LinearLayout,
    images: MutableList<JSONObject>,
    locked: Boolean,
    save: () -> Unit,
) {
    view.removeAllViews()
    promptImageThumbnails(
        view,
        images,
        false,
        if (locked) null
        else
            fun() {
                save()
                renderQuestionImages(view, images, false, save)
            },
    )
    view.setVisibility(if (images.isEmpty()) View.GONE else View.VISIBLE)
}
