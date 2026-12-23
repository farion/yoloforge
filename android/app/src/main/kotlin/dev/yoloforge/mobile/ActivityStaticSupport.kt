package dev.yoloforge.mobile

import android.animation.ValueAnimator
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.BitmapFactory.Options
import android.text.TextUtils
import android.util.Base64
import android.view.animation.Animation
import android.view.animation.LinearInterpolator
import android.view.animation.RotateAnimation
import android.widget.ImageView
import android.widget.TextView
import dev.yoloforge.mobile.Api.HttpFailure
import dev.yoloforge.mobile.IntentDraftState.Companion.key
import dev.yoloforge.mobile.IntentFlow.IncompatibleServer
import dev.yoloforge.mobile.IntentFlow.RunPhase
import dev.yoloforge.mobile.MainActivity.Companion.DISCUSSION_PROMPT
import dev.yoloforge.mobile.MainActivity.Companion.IMPLEMENTATION_PROMPT
import dev.yoloforge.mobile.MainActivity.Companion.MANUAL_PROMPT
import dev.yoloforge.mobile.MainActivity.Companion.QUEUED_PROMPT
import dev.yoloforge.mobile.MainActivity.ProjectAgentStatus
import dev.yoloforge.mobile.ModelLabels.label
import dev.yoloforge.mobile.Updates.latest
import java.io.File
import java.io.IOException
import java.util.UUID
import kotlin.math.max
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject

internal fun connectionFailureReason(failure: Exception): String? {
    if (failure is HttpFailure) return "HTTP " + failure.status
    if (failure is IncompatibleServer) return failure.message
    return failure.javaClass.getSimpleName()
}

internal fun truncate(label: TextView) {
    label.setSingleLine(true)
    label.setEllipsize(TextUtils.TruncateAt.END)
}

internal fun releasesPath(project: String): String {
    return "/v1/projects/" + project + "/releases"
}

internal fun projectPath(project: JSONObject): String {
    return "/v1/projects/" + project.optString("id")
}

fun projectLogo(project: JSONObject?): Bitmap? {
    val logo = if (project == null) null else project.optJSONObject("logo")
    if (logo == null) return null
    val encoded = logo.optString("png_base64")
    if (encoded.isEmpty() || encoded.length > 131072) return null
    try {
        val data = Base64.decode(encoded, Base64.DEFAULT)
        val size = Options()
        size.inJustDecodeBounds = true
        BitmapFactory.decodeByteArray(data, 0, data.size, size)
        if (size.outWidth != 128 || size.outHeight != 128 || ("image/png" != size.outMimeType)) return null
        return BitmapFactory.decodeByteArray(data, 0, data.size)
    } catch (ignored: IllegalArgumentException) {
        return null
    }
}

internal fun syncPath(project: String): String {
    return "/v1/projects/" + project + "/sync-repair"
}

@Throws(JSONException::class)
internal fun newRequest(): JSONObject {
    return JSONObject().put("request_id", UUID.randomUUID().toString())
}

internal fun isAgentRun(command: JSONObject?): Boolean {
    return command != null && "run_agent" == command.optString("kind")
}

internal fun role(command: JSONObject?): String {
    val spec = if (command == null) null else command.optJSONObject("agent_spec")
    return if (spec == null) "" else spec.optString("role")
}

internal fun projectAgentStatus(
    scoped: Boolean,
    count: Int,
    latest: JSONObject?
): ProjectAgentStatus {
    if (scoped) return ProjectAgentStatus(
        count.toString() + " aktiv · im Rahmen eines Intents",
        if (count == 0) FactoryStyle.MUTED else FactoryStyle.BLUE
    )
    if (latest == null) return ProjectAgentStatus("Noch keine Session", FactoryStyle.MUTED)
    return when (latest.optString("state")) {
        "accepted" -> ProjectAgentStatus("In Arbeit", FactoryStyle.BLUE)
        "waiting_input" -> ProjectAgentStatus("Wartet auf Eingabe", FactoryStyle.PURPLE)
        "finalizing" -> ProjectAgentStatus("Wird abgeschlossen", FactoryStyle.BLUE)
        "pending" -> ProjectAgentStatus("Wartet auf Start", FactoryStyle.AMBER)
        "failed" -> ProjectAgentStatus("Letzter Lauf fehlgeschlagen", FactoryStyle.RED)
        else -> ProjectAgentStatus("Bereit", FactoryStyle.GREEN)
    }
}

internal fun sessionRoot(command: JSONObject): String {
    val spec = command.optJSONObject("agent_spec")
    val continuation = if (spec == null) null else spec.optJSONObject("continuation")
    return if (continuation == null) command.optString("id") else continuation.optString(
        "root_command_id",
        command.optString("id")
    )
}

internal fun records(input: JSONArray?): MutableList<JSONObject> {
    val list: MutableList<JSONObject> = ArrayList<JSONObject>()
    if (input != null) for (i in 0..<input.length()) {
        val obj = input.optJSONObject(i)
        if (obj != null) list.add(obj)
    }
    return list
}

internal fun animateNavigationGear(icon: ImageView, working: Boolean) {
    icon.clearAnimation()
    if (!working || !ValueAnimator.areAnimatorsEnabled()) return
    val spin = RotateAnimation(
        0f, 360f,
        Animation.RELATIVE_TO_SELF, 0.5f,
        Animation.RELATIVE_TO_SELF, 0.5f
    )
    spin.setDuration(2400)
    spin.setRepeatCount(Animation.INFINITE)
    spin.setInterpolator(LinearInterpolator())
    icon.startAnimation(spin)
}

internal fun ticketReference(ticket: JSONObject?): String {
    return IntentFlow.field(ticket, "key")
}

internal fun finishedIntent(ticket: JSONObject?): Boolean {
    return ticket != null && mutableListOf<String>(
        "done",
        "cancelled"
    ).contains(IntentFlow.state(ticket).lifecycle)
}

internal fun directConversationRun(flow: IntentFlow, direct: JSONObject?): JSONObject? {
    val current = flow.find("commands", IntentFlow.field(direct, "current_command_id"))
    if ("merger" == IntentFlow.field(
            IntentFlow.spec(current),
            "role"
        )
    ) return flow.latestRun(IntentFlow.field(direct, "root_command_id"))
    return current
}

internal fun followsRun(flow: IntentFlow, run: JSONObject?, ticket: JSONObject?): Boolean {
    return run != null && (ticket == null || !listOf<RunPhase?>(
        RunPhase.ORCHESTRATOR,
        RunPhase.MERGER
    ).contains(RunPhase.of(run)))
            && IntentFlow.field(
        run,
        "id"
    ) == IntentFlow.field(flow.latestRun(IntentFlow.root(run)), "id")
}

internal fun discussionPromptPath(ticket: JSONObject?): String {
    return "/v1/tasks/" + IntentFlow.field(ticket, "id") + DISCUSSION_PROMPT
}

internal fun implementationPromptPath(ticket: JSONObject?): String {
    return "/v1/tasks/" + IntentFlow.field(ticket, "id") + IMPLEMENTATION_PROMPT
}

internal fun manualDirectActions(direct: JSONObject?): Boolean {
    return IntentFlow.directOpen(direct) && !direct!!.optBoolean("release_agent")
}

internal fun sessionDraftKey(base: String, path: String?): String {
    return "session-prompt:" + base + ":" + path
}

internal fun queuedPromptPath(root: String): String {
    return "/v1/commands/" + root + QUEUED_PROMPT
}

@Throws(Exception::class)
internal fun promptImageBytes(image: JSONObject): ByteArray {
    val encoded = image.getString("data")
    val limit = 4 * 1024 * 1024
    if (encoded.length > limit * 4 / 3 + 4) throw IOException("Image exceeds preview limit")
    val bytes = Base64.decode(encoded, Base64.DEFAULT)
    if (bytes.size > limit) throw IOException("Image exceeds preview limit")
    return bytes
}

@Throws(IOException::class)
internal fun decodePreviewBitmap(source: PreviewBitmapSource, maxSide: Int): Bitmap {
    val options = Options()
    options.inJustDecodeBounds = true
    decodeBitmap(source, options)
    if (options.outWidth <= 0 || options.outHeight <= 0 || options.outWidth > 8192 || options.outHeight > 8192) throw IOException(
        "Invalid image dimensions"
    )
    options.inJustDecodeBounds = false
    options.inSampleSize = 1
    while (max(
            options.outWidth,
            options.outHeight
        ) / options.inSampleSize > maxSide
    ) options.inSampleSize *= 2
    val bitmap = decodeBitmap(source, options) ?: throw IOException("Invalid image data")
    return bitmap
}

internal fun decodeBitmap(source: PreviewBitmapSource, options: Options?): Bitmap? = when (source) {
    is PreviewBitmapSource.Inline -> BitmapFactory.decodeByteArray(
        source.bytes,
        0,
        source.bytes.size,
        options
    )
    is PreviewBitmapSource.Stored -> BitmapFactory.decodeFile(source.file.path, options)
}

internal fun detailPreview(text: String): String {
    // Ellipsizing a TextView does not bound the input passed to layout or accessibility.
    var end = 512
    if (text.length <= end) return text
    if (Character.isSurrogatePair(text.get(end - 1), text.get(end))) end--
    return text.substring(0, end) + "…"
}

internal fun releaseMutationPath(path: String): Boolean {
    return path.contains("/releases") || path.endsWith("/release-agent") || path.endsWith("/project-engineer")
}

internal fun sessionPromptPath(path: String): Boolean {
    return path.startsWith("/v1/tasks/") && path.endsWith("/inputs") || path.endsWith(MANUAL_PROMPT) || path.endsWith(QUEUED_PROMPT) || path.endsWith(
        DISCUSSION_PROMPT
    ) || path.endsWith(IMPLEMENTATION_PROMPT) || path.startsWith("/v1/directs/") && path.endsWith(
        "/prompt"
    )
}
