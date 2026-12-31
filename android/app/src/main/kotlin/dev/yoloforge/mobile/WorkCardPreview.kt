package dev.yoloforge.mobile

import android.graphics.Typeface
import android.text.Spanned
import android.text.style.AbsoluteSizeSpan
import android.text.style.BackgroundColorSpan
import android.text.style.ForegroundColorSpan
import android.text.style.StyleSpan
import android.text.style.TypefaceSpan
import android.text.style.UnderlineSpan
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.sp

/** Preserve the transcript preview's original styled spans instead of flattening them. */
internal fun previewAnnotatedText(text: CharSequence): AnnotatedString {
    val result = AnnotatedString.Builder(text.toString())
    if (text is Spanned)
        for (span in text.getSpans(0, text.length, Any::class.java)) {
            val style =
                when (span) {
                    is ForegroundColorSpan -> SpanStyle(color = Color(span.foregroundColor))
                    is BackgroundColorSpan -> SpanStyle(background = Color(span.backgroundColor))
                    is AbsoluteSizeSpan ->
                        if (span.dip) SpanStyle(fontSize = span.size.sp) else null
                    is StyleSpan ->
                        SpanStyle(
                            fontWeight =
                                if (span.style and Typeface.BOLD != 0) FontWeight.Bold else null,
                            fontStyle =
                                if (span.style and Typeface.ITALIC != 0) FontStyle.Italic else null,
                        )
                    is TypefaceSpan ->
                        if (span.family == "monospace") SpanStyle(fontFamily = FontFamily.Monospace)
                        else null
                    is UnderlineSpan -> SpanStyle(textDecoration = TextDecoration.Underline)
                    else -> null
                } ?: continue
            val start = text.getSpanStart(span).coerceIn(0, text.length)
            val end = text.getSpanEnd(span).coerceIn(start, text.length)
            result.addStyle(style, start, end)
        }
    return result.toAnnotatedString()
}
