package dev.yoloforge.mobile

import android.content.Intent
import android.net.Uri
import android.view.View
import android.widget.LinearLayout
import dev.yoloforge.mobile.AndroidNavigationState.snapshot
import dev.yoloforge.mobile.PromptDelivery.target
import java.util.function.Consumer
import org.json.JSONObject

internal fun MainActivity.launchDocument(intent: Intent, request: Int) {
    documents.launch(intent, request)
}

internal fun MainActivity.addImage(uri: Uri) {
    try {
        appendAttachment(uri, images, promptFiles)
        updateIntentAttachments()
        saveDraft()
        prompt!!.requestFocus()
    } catch (e: Exception) {
        message(e.message)
    }
}

internal fun MainActivity.pickAttachment(request: Int) {
    launchDocument(
        Intent(Intent.ACTION_OPEN_DOCUMENT).setType("*/*")
            .addCategory(Intent.CATEGORY_OPENABLE), request
    )
}

internal fun MainActivity.pickQuestionImage(target: Consumer<Uri>) {
    documents!!.pickQuestionImage(target)
}

internal fun MainActivity.questionImagesSupported(question: JSONObject): Boolean {
    val id = IntentFlow.field(question.optJSONObject("external"), "external_id")
    return IntentFlow(snapshot).supports("question-answer-images-v1")
            && !id.startsWith("intent-clarification-") && !id.startsWith("routing-clarification-")
}

internal fun MainActivity.renderQuestionImages(
    view: LinearLayout,
    images: MutableList<JSONObject>,
    locked: Boolean,
    save: Runnable
) {
    view.removeAllViews()
    promptImageThumbnails(view, images, false, if (locked) null else Runnable {
        save.run()
        renderQuestionImages(view, images, false, save)
    })
    view.setVisibility(if (images.isEmpty()) View.GONE else View.VISIBLE)
}
