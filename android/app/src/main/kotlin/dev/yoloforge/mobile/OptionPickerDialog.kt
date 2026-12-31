package dev.yoloforge.mobile

import android.content.Context
import android.view.ViewGroup
import android.view.Window
import androidx.activity.ComponentDialog
import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp

/** One native window supplies lifecycle/saved-state owners; every visible control is Compose. */
internal abstract class OptionPickerDialog(context: Context) : ComponentDialog(context) {
    protected val completion = PickerCompletion()
    protected open val maxWidthDp: Int = 560

    init {
        requestWindowFeature(Window.FEATURE_NO_TITLE)
        setCanceledOnTouchOutside(true)
    }

    protected fun content(body: @Composable () -> Unit) {
        setContentView(
            ComposeView(context).apply {
                setViewCompositionStrategy(
                    ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
                )
                setContent { YoloTheme { body() } }
            }
        )
    }

    override fun show() {
        super.show()
        val metrics = context.resources.displayMetrics
        window?.apply {
            setBackgroundDrawableResource(android.R.color.transparent)
            setLayout(
                minOf(
                    metrics.widthPixels - FactoryStyle.dp(context, 32),
                    FactoryStyle.dp(context, maxWidthDp),
                ),
                ViewGroup.LayoutParams.WRAP_CONTENT,
            )
        }
    }

    override fun dismiss() {
        completion.close()
        super.dismiss()
    }
}

internal class OptionMessageDialog(
    context: Context,
    title: String,
    message: CharSequence,
    buttonLabel: String = "OK",
) : OptionPickerDialog(context) {
    private val messageText = buildAnnotatedString {
        append(message.toString())
        if (message is android.text.Spanned) {
            for (span in
                message.getSpans(0, message.length, android.text.style.StyleSpan::class.java)) {
                if (span.style and android.graphics.Typeface.BOLD != 0)
                    addStyle(
                        SpanStyle(fontWeight = FontWeight.Bold),
                        message.getSpanStart(span),
                        message.getSpanEnd(span),
                    )
            }
        }
    }

    init {
        setTitle(title)
        val metrics = context.resources.displayMetrics
        content {
            OptionMessageScreen(
                title,
                messageText,
                buttonLabel,
                metrics.heightPixels * .8f / metrics.density,
                ::dismiss,
            )
        }
    }
}
