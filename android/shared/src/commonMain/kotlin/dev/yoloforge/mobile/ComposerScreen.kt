package dev.yoloforge.mobile

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LocalMinimumInteractiveComponentSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.error
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.flow.collectLatest

@Composable
fun <U> ComposerBody(
    platform: ComposerPlatform<U>,
    field: TextFieldState,
    state: ComposerUiState,
    focus: FocusRequester,
    focusRequests: Int,
    edit: (String) -> Unit,
    send: (String) -> Unit,
    paste: (U) -> Unit,
    preview: (Int) -> Unit,
    removeFile: (Int) -> Unit,
    description: String = "OpenCode-Prompt",
    hint: String? = null,
    minLines: Int = if (state.answering) 3 else 1,
    maxLines: Int = 5,
    submitOnEnter: Boolean = true,
    error: String? = null,
    focusChanged: (Boolean) -> Unit = {},
    selectOriginal: (Int, Boolean) -> Unit = { _, _ -> },
) {
    val editNow by rememberUpdatedState(edit)
    val focusManager = LocalFocusManager.current
    val keyboard = LocalSoftwareKeyboardController.current
    LaunchedEffect(field) { snapshotFlow { field.text.toString() }.collectLatest { editNow(it) } }
    LaunchedEffect(state.editable) {
        if (!state.editable) {
            focusManager.clearFocus()
            keyboard?.hide()
        }
    }
    LaunchedEffect(focusRequests) { if (focusRequests > 0 && state.editable) focus.requestFocus() }
    val pasteModifier = with(platform) { Modifier.imagePaste(state.editable, paste) }
    Column(Modifier.fillMaxWidth()) {
        ComposerAttachments(
            platform,
            state.images,
            state.files,
            state.attachmentsEditable,
            preview,
            removeFile,
            selectOriginal = selectOriginal,
        )
        Row(
            Modifier.fillMaxWidth()
                .background(Color(FactoryColors.CELL))
                .alpha(if (state.editable) 1f else 0.6f)
                .drawBehind {
                    drawRect(Color(FactoryColors.BLUE), size = Size(6.dp.toPx(), size.height))
                }
        ) {
            BasicTextField(
                state = field,
                enabled = state.editable,
                lineLimits =
                    TextFieldLineLimits.MultiLine(
                        minHeightInLines = minLines,
                        maxHeightInLines = maxLines,
                    ),
                textStyle =
                    TextStyle(
                        color = Color(FactoryColors.TEXT),
                        fontFamily = FontFamily.Monospace,
                        fontSize = 14.sp,
                    ),
                cursorBrush = SolidColor(Color(FactoryColors.BLUE)),
                modifier =
                    Modifier.weight(1f)
                        .focusRequester(focus)
                        .onFocusChanged { focusChanged(it.isFocused) }
                        .then(pasteModifier)
                        .semantics {
                            contentDescription = description
                            stateDescription = state.blocked.orEmpty()
                            if (error != null) this.error(error)
                        }
                        .onPreviewKeyEvent { key ->
                            if (!state.editable) return@onPreviewKeyEvent false
                            val result = platform.key(key, state.answering, submitOnEnter)
                            if (result.newline)
                                field.edit {
                                    val start = selection.min
                                    replace(start, selection.max, "\n")
                                    selection = TextRange(start + 1)
                                }
                            result.delivery?.let(send)
                            result.consumed
                        },
                decorator = { input ->
                    Box(
                        Modifier.fillMaxWidth()
                            .heightIn(min = 46.dp)
                            .testTag("prompt-field")
                            .padding(start = 18.dp, end = 12.dp, top = 11.dp, bottom = 11.dp),
                        contentAlignment = Alignment.CenterStart,
                    ) {
                        Box(Modifier.testTag("prompt-content")) {
                            if (field.text.isEmpty() && (!state.answering || state.editable)) {
                                Text(
                                    hint
                                        ?: if (state.answering) "Antwort eingeben …"
                                        else "OpenCode-Prompt",
                                    color = Color(FactoryColors.HINT),
                                    style =
                                        TextStyle(
                                            fontFamily = FontFamily.Monospace,
                                            fontStyle = FontStyle.Italic,
                                            fontSize = 14.sp,
                                        ),
                                )
                            }
                            input()
                        }
                    }
                },
            )
        }
        if (error != null) Text(error, color = Color(FactoryColors.RED))
    }
}

@Composable
fun ComposerActions(
    platform: ComposerPlatform<*>,
    state: ComposerUiState,
    send: (String) -> Unit,
    attach: () -> Unit,
    attachmentMenu: List<Pair<String, () -> Unit>> = emptyList(),
    navigation: @Composable () -> Unit = {},
) {
    CompositionLocalProvider(LocalMinimumInteractiveComponentSize provides 40.dp) {
        CompactComposerActions(platform, state, send, attach, attachmentMenu, navigation)
    }
}

@Composable
private fun CompactComposerActions(
    platform: ComposerPlatform<*>,
    state: ComposerUiState,
    send: (String) -> Unit,
    attach: () -> Unit,
    attachmentMenu: List<Pair<String, () -> Unit>>,
    navigation: @Composable () -> Unit,
) {
    var menu by remember { mutableStateOf(false) }
    Row(
        modifier =
            Modifier.fillMaxWidth()
                .background(Color(FactoryColors.CONTROL))
                .testTag("prompt-actions"),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.weight(1f)) { navigation() }
        if (state.attachVisible) {
            Box {
                var open by remember { mutableStateOf(false) }
                IconButton(
                    onClick = { if (attachmentMenu.isEmpty()) attach() else open = true },
                    enabled = state.attachBlocked == null,
                    modifier =
                        Modifier.size(40.dp).semantics {
                            stateDescription = state.attachBlocked.orEmpty()
                        },
                ) {
                    Icon(platform.paperclip(), state.attachLabel)
                }
                DropdownMenu(
                    open && attachmentMenu.isNotEmpty() && state.attachBlocked == null,
                    onDismissRequest = { open = false },
                ) {
                    for ((label, action) in attachmentMenu) {
                        DropdownMenuItem(
                            text = { Text(label) },
                            onClick = {
                                open = false
                                action()
                            },
                        )
                    }
                }
            }
        }
        val enabled = state.blocked == null
        val colors = ButtonDefaults.buttonColors()
        Surface(
            shape = FactoryControlShape,
            color = if (enabled) colors.containerColor else colors.disabledContainerColor,
            modifier = Modifier.testTag("prompt-send-group"),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Button(
                    onClick = { send(state.defaultDelivery) },
                    enabled = enabled,
                    shape = RectangleShape,
                    contentPadding = PaddingValues(horizontal = 12.dp, vertical = 4.dp),
                    colors =
                        ButtonDefaults.buttonColors(
                            containerColor = Color.Transparent,
                            disabledContainerColor = Color.Transparent,
                        ),
                    modifier =
                        Modifier.heightIn(min = 40.dp).semantics {
                            contentDescription = state.actionDescription
                            stateDescription = state.blocked.orEmpty()
                        },
                ) {
                    Text(state.sendLabel, maxLines = 1)
                }
                if (state.deliveryMenu) {
                    val labels = platform.deliveryLabels()
                    Box {
                        IconButton(
                            onClick = { menu = true },
                            enabled = enabled,
                            modifier =
                                Modifier.size(40.dp).semantics {
                                    stateDescription = state.blocked.orEmpty()
                                },
                        ) {
                            Icon(
                                platform.caret(),
                                labels.action,
                                tint =
                                    if (enabled) MaterialTheme.colorScheme.onPrimary
                                    else colors.disabledContentColor,
                            )
                        }
                        DropdownMenu(menu, onDismissRequest = { menu = false }) {
                            for ((mode, label) in
                                listOf(
                                    "queue" to labels.queue,
                                    "steer" to labels.steer,
                                    "interrupt" to
                                        if (state.intentImplementation) labels.interruptNow
                                        else labels.interrupt,
                                )) {
                                if (state.intentImplementation && mode == "queue") continue
                                DropdownMenuItem(
                                    text = { Text(label) },
                                    onClick = {
                                        menu = false
                                        send(mode)
                                    },
                                )
                            }
                        }
                    }
                }
            }
        }
    }
}
