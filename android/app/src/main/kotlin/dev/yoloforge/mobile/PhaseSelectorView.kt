package dev.yoloforge.mobile

import android.annotation.SuppressLint
import android.content.Context
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import kotlin.math.roundToInt

/** Composition/window anchor only. Selection and status are rendered together in Compose. */
@SuppressLint("ViewConstructor")
internal class PhaseSelectorView(context: Context, private val status: PhaseStatusState) :
    AbstractComposeView(context) {
    data class Entry(
        val title: String,
        val icon: Int,
        val color: Int,
        val selected: Boolean,
        val open: (() -> Unit)?,
        val attempts: List<Entry>,
        val runner: RunnerPresentation = RunnerPresentation(),
        val intentState: IntentState? = null,
        val stateSince: Long = 0,
    )

    private var entries by mutableStateOf<List<Entry>>(emptyList())
    private var selectorBounds: OverflowAnchorBounds? = null

    init {
        setViewCompositionStrategy(
            ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
        )
    }

    fun render(entries: List<Entry>) {
        this.entries = entries.toList()
    }

    fun textBlocks(): List<String> {
        val selected = entries.firstOrNull { it.selected } ?: entries.firstOrNull()
        return (selected?.let { listOf(it.title, "Ansicht auswählen: ${it.title}") }
            ?: emptyList()) + if (status.value.visible) listOf(status.value.text) else emptyList()
    }

    @Composable
    override fun Content() {
        val shown =
            entries.map {
                it.copy(
                    color =
                        it.runner.color(intentWaitColor(it.intentState, it.stateSince, it.color))
                )
            }
        YoloTheme {
            PhaseSelectorScreen(
                shown,
                status.value,
                open = { OverflowMenu.open(this, { populate(it, entries) }, selectorBounds) },
                positioned = { rect ->
                    selectorBounds =
                        OverflowAnchorBounds(
                            rect.left.roundToInt(),
                            rect.top.roundToInt(),
                            rect.right.roundToInt(),
                            rect.bottom.roundToInt(),
                        )
                },
            )
        }
    }

    private fun populate(menu: OverflowMenu, entries: List<Entry>) {
        for (entry in entries) {
            val color =
                entry.intentState
                    ?.takeIf { it.pillStatus == "technical" }
                    ?.let {
                        if (
                            it.presentationStatus(entry.stateSince, System.currentTimeMillis()) ==
                                "waiting"
                        )
                            FactoryStyle.BLUE
                        else FactoryStyle.AMBER
                    } ?: entry.color
            menu.choice(
                entry.title,
                entry.selected,
                entry.icon,
                entry.runner.color(color),
                entry.open,
            )
            if (entry.open != null && entry.attempts.isNotEmpty())
                menu.submenu(
                    "${entry.title} · Versuche",
                    { populate(it, entries) },
                    { populate(it, entry.attempts) },
                )
        }
    }
}
