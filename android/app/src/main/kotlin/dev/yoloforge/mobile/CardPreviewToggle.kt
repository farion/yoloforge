package dev.yoloforge.mobile

import android.widget.LinearLayout

internal fun MainActivity.cardPreviewToggle(
    parent: LinearLayout,
    visible: Boolean,
    change: (Boolean) -> Unit,
) {
    val button = navigationIcon(parent, R.drawable.ic_terminal_window, "CLI-Vorschau") {}
    button.checked = visible
    button.action = {
        val next = button.checked != true
        button.checked = next
        change(next)
    }
}
