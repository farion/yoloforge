package dev.yoloforge.mobile

import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.awaitLongPressOrCancellation
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.DpOffset

internal enum class MediaAction {
    Preview,
    External,
    Save,
}

internal class MediaLinks(val dispatch: (String, MediaAction) -> Unit) : (String) -> Unit {
    override fun invoke(target: String) = dispatch(target, MediaAction.Preview)
}

@Composable
internal fun MediaLinkText(text: AnnotatedString, links: MediaLinks) {
    val density = LocalDensity.current
    var layout by remember { mutableStateOf<TextLayoutResult?>(null) }
    var menu by remember(text) { mutableStateOf<Pair<String, DpOffset>?>(null) }
    androidx.compose.foundation.layout.Box {
        val gestures =
            Modifier.pointerInput(text, links) {
                awaitEachGesture {
                    val down = awaitFirstDown(requireUnconsumed = false)
                    val result = layout ?: return@awaitEachGesture
                    val index = result.getOffsetForPosition(down.position)
                    if (
                        index >= text.length ||
                            !result.getBoundingBox(index).contains(down.position)
                    )
                        return@awaitEachGesture
                    val link =
                        text.getLinkAnnotations(index, index + 1).firstOrNull()?.item
                            as? LinkAnnotation.Clickable ?: return@awaitEachGesture
                    if (TranscriptMarkdown.webTarget(link.tag)) return@awaitEachGesture
                    val press = awaitLongPressOrCancellation(down.id) ?: return@awaitEachGesture
                    press.consume()
                    menu =
                        link.tag to
                            with(density) {
                                DpOffset(
                                    down.position.x.toDp(),
                                    (down.position.y - result.size.height).toDp(),
                                )
                            }
                    do {
                        val event = awaitPointerEvent(PointerEventPass.Initial)
                        event.changes.forEach { it.consume() }
                    } while (event.changes.any { it.pressed })
                }
            }
        TranscriptText(text, FactoryStyle.TEXT, gestures) { layout = it }
        menu?.let { (target, offset) ->
            DropdownMenu(expanded = true, onDismissRequest = { menu = null }, offset = offset) {
                val ext =
                    target
                        .substringBefore('#')
                        .substringBefore('?')
                        .substringAfterLast('.', "")
                        .lowercase()
                if (ext in setOf("png", "jpg", "jpeg", "gif", "webp", "glb")) {
                    DropdownMenuItem(
                        text = { Text(stringResource(R.string.preview_external)) },
                        onClick = {
                            menu = null
                            links.dispatch(target, MediaAction.External)
                        },
                    )
                }
                DropdownMenuItem(
                    text = { Text(stringResource(R.string.preview_save)) },
                    onClick = {
                        menu = null
                        links.dispatch(target, MediaAction.Save)
                    },
                )
            }
        }
    }
}
