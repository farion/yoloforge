package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.PlatformTextStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.sp

/** Match the transcript's body typography and font scaling, without selectable blank text. */
@Composable
internal fun transcriptLineHeight(): Dp {
    val style =
        TextStyle(
            fontFamily = FontFamily.Monospace,
            fontSize = 14.sp,
            platformStyle = PlatformTextStyle(includeFontPadding = false),
        )
    val height = rememberTextMeasurer().measure("M", style).size.height
    return with(LocalDensity.current) { height.toDp() }
}

/** One empty line on either side of the surface, and one inside each vertical edge. */
@Composable
internal fun TranscriptBox(
    tag: String,
    modifier: Modifier,
    horizontal: Dp,
    content: @Composable ColumnScope.() -> Unit,
) {
    val line = transcriptLineHeight()
    Column(Modifier.fillMaxWidth().testTag("$tag-spacing").padding(vertical = line)) {
        Column(
            Modifier.fillMaxWidth()
                .testTag(tag)
                .then(modifier)
                .padding(horizontal = horizontal, vertical = line),
            content = content,
        )
    }
}
