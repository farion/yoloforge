package dev.yoloforge.mobile

import android.content.Context
import android.view.ViewGroup
import android.view.Window
import androidx.activity.ComponentDialog
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.font.FontWeight

/** One native window supplies lifecycle/saved-state owners; every visible control is Compose. */
internal abstract class OptionPickerDialog(context: Context) : ComponentDialog(context) {
    protected val completion = PickerCompletion()
    protected open val maxWidthDp: Int = 560

    init {
        requestWindowFeature(Window.FEATURE_NO_TITLE)
        setCanceledOnTouchOutside(true)
    }

    protected fun content(body: @Composable () -> Unit) {
        setContentView(ComposeView(context).apply {
            setViewCompositionStrategy(ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool)
            setContent { YoloTheme { body() } }
        })
    }

    override fun show() {
        super.show()
        val metrics = context.resources.displayMetrics
        window?.apply {
            setBackgroundDrawableResource(android.R.color.transparent)
            setLayout(minOf(metrics.widthPixels - FactoryStyle.dp(context, 32), FactoryStyle.dp(context, maxWidthDp)),
                ViewGroup.LayoutParams.WRAP_CONTENT)
        }
    }

    override fun dismiss() {
        completion.close()
        super.dismiss()
    }
}

@Composable
internal fun PickerFrame(
    title: String,
    description: String?,
    maxHeight: Float,
    body: @Composable ColumnScope.() -> Unit,
    footer: @Composable () -> Unit,
) {
    Surface(shape = MaterialTheme.shapes.extraLarge) {
        Column(Modifier.fillMaxWidth().heightIn(max = maxHeight.dp).testTag("option-picker-dialog").padding(24.dp)) {
            Text(title, Modifier.semantics { heading() }, style = MaterialTheme.typography.headlineSmall)
            if (description != null) Text(description, Modifier.padding(top = 12.dp), color = Color(FactoryStyle.MUTED), fontSize = 14.sp)
            body()
            footer()
        }
    }
}

@Composable
internal fun PickerButtons(cancel: () -> Unit, save: (() -> Unit)?, enabled: Boolean = true, cancelLabel: String = "Abbrechen") {
    FlowRow(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
        TextButton(onClick = cancel) { Text(cancelLabel) }
        if (save != null) TextButton(onClick = save, enabled = enabled) { Text("Speichern") }
    }
}

internal class OptionMessageDialog @JvmOverloads constructor(
    context: Context, title: String, message: CharSequence, buttonLabel: String = "OK",
) : OptionPickerDialog(context) {
    private val messageText = buildAnnotatedString {
            append(message.toString())
            if (message is android.text.Spanned) {
                for (span in message.getSpans(0, message.length, android.text.style.StyleSpan::class.java)) {
                    if (span.style and android.graphics.Typeface.BOLD != 0)
                        addStyle(SpanStyle(fontWeight = FontWeight.Bold), message.getSpanStart(span), message.getSpanEnd(span))
                }
            }
    }

    init {
        setTitle(title)
        val metrics = context.resources.displayMetrics
        content {
            PickerFrame(title, null, metrics.heightPixels * .8f / metrics.density, {
                Text(messageText, Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState()).padding(top = 12.dp))
            }, {
                FlowRow(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                    TextButton(onClick = ::dismiss) { Text(buttonLabel) }
                }
            })
        }
    }
}
