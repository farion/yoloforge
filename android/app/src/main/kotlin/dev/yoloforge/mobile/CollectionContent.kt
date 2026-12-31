package dev.yoloforge.mobile

import android.content.Context
import android.widget.LinearLayout
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.material3.Button
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp

/** Mounting boundary for Compose blocks in Activity-owned page/scroll containers. */
internal class CollectionContent(context: Context) : AbstractComposeView(context) {
    private var content by mutableStateOf<(@Composable () -> Unit)?>(null)
    private var labels: List<String> = emptyList()

    init {
        setViewCompositionStrategy(
            ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
        )
    }

    fun show(labels: List<String>, content: @Composable () -> Unit) {
        this.labels = labels
        this.content = content
    }

    fun textBlocks() = labels

    fun labels(value: List<String>) {
        labels = value
    }

    @Composable
    override fun Content() {
        YoloTheme { Column(Modifier.fillMaxWidth()) { content?.invoke() } }
    }
}

internal fun MainActivity.collectionContent(
    target: LinearLayout = page,
    labels: List<String> = emptyList(),
    content: @Composable () -> Unit,
): CollectionContent =
    CollectionContent(this).also {
        it.show(labels, content)
        target.addView(it, LinearLayout.LayoutParams(-1, -2))
    }

internal fun MainActivity.collectionAction(
    target: LinearLayout,
    title: String,
    action: () -> Unit,
) {
    collectionContent(target, listOf(title)) { CollectionAction(title, action) }
}

internal data class CollectionTab(val title: String, val count: Int)

@Composable
internal fun CollectionFilters(
    tabs: List<CollectionTab>,
    selected: Int,
    select: (Int) -> Unit,
    query: String? = null,
    search: (String) -> Unit = {},
) {
    val input = remember(query) { TextFieldState(query.orEmpty()) }
    Column(
        Modifier.fillMaxWidth().padding(bottom = 12.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        if (query != null)
            OutlinedTextField(
                state = input,
                modifier =
                    Modifier.fillMaxWidth().semantics {
                        contentDescription = "Intents durchsuchen …"
                    },
                label = { Text("Intents durchsuchen …") },
                lineLimits = TextFieldLineLimits.SingleLine,
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                onKeyboardAction = { search(input.text.toString()) },
            )
        Row {
            for ((index, tab) in tabs.withIndex()) Box(
                Modifier.weight(1f)
                    .padding(end = if (index < tabs.lastIndex) 6.dp else 0.dp)
                    .height(44.dp)
                    .background(
                        if (selected == index) Color(FactoryStyle.SELECTED) else Color.Transparent,
                        RoundedCornerShape(2.dp),
                    )
                    .drawWithContent {
                        drawContent()
                        if (selected == index)
                            drawRect(
                                Color(FactoryStyle.BLUE),
                                Offset(0f, size.height - 3.dp.toPx()),
                                Size(size.width, 3.dp.toPx()),
                            )
                    }
                    .clickable { select(index) }
                    .semantics { this.selected = selected == index },
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    tab.title + if (tab.count >= 0) " (${tab.count})" else "",
                    color = Color(if (selected == index) FactoryStyle.TEXT else FactoryStyle.MUTED),
                    maxLines = 1,
                )
            }
        }
    }
}

@Composable
internal fun CollectionMessage(text: String) {
    Text(
        text,
        Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 24.dp),
        color = Color(FactoryStyle.MUTED),
    )
}

@Composable
internal fun CollectionAction(label: String, action: () -> Unit) {
    Button(onClick = action, shape = FactoryControlShape, modifier = Modifier.fillMaxWidth()) {
        Text(label)
    }
}
