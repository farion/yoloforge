package dev.yoloforge.mobile

import android.graphics.Rect
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.widget.FrameLayout
import android.widget.PopupWindow
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Checkbox
import androidx.compose.material3.Icon
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import androidx.lifecycle.findViewTreeLifecycleOwner
import androidx.lifecycle.setViewTreeLifecycleOwner
import androidx.savedstate.findViewTreeSavedStateRegistryOwner
import androidx.savedstate.setViewTreeSavedStateRegistryOwner

internal enum class OverflowRowKind {
    ACTION,
    TOGGLE,
    CHOICE,
    SUBMENU,
}

internal data class OverflowAnchorBounds(
    val left: Int,
    val top: Int,
    val right: Int,
    val bottom: Int,
) {
    fun offsets(
        hostWidth: Int,
        hostHeight: Int,
        alignedRight: Boolean,
        paddingTop: Int,
    ): Pair<Int, Int> =
        (if (alignedRight) right - hostWidth else left) to (bottom - hostHeight - paddingTop)
}

internal data class OverflowRow(
    val title: String,
    val kind: OverflowRowKind,
    val icon: Int = 0,
    val color: Int = FactoryStyle.TEXT,
    val blocked: String? = null,
    val checked: Boolean = false,
    val activate: () -> Unit = {},
    val change: (Boolean) -> Unit = {},
)

/**
 * PopupWindow is only the anchor/window boundary. Rows, scrolling and disabled help are Compose.
 */
internal class OverflowMenu
private constructor(private val anchor: View, private val bounds: OverflowAnchorBounds? = null) {
    private val context = anchor.context
    private val entries = ArrayList<OverflowRow>()
    private var displayed by mutableStateOf<List<OverflowRow>>(emptyList())
    private var page by mutableIntStateOf(0)
    private var maxHeight by mutableFloatStateOf(1f)
    private val completion = PickerCompletion()
    private val view =
        ComposeView(context).apply {
            setViewCompositionStrategy(
                ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
            )
            setContent { YoloTheme { key(page) { OverflowScreen(displayed, maxHeight) } } }
        }
    // The production WindowRecomposer resolves the child of android.R.id.content.
    // Without this boundary it uses PopupDecorView, outside the owners on our view tree.
    private val content =
        FrameLayout(context).apply {
            id = android.R.id.content
            setViewTreeLifecycleOwner(anchor.findViewTreeLifecycleOwner())
            setViewTreeSavedStateRegistryOwner(anchor.findViewTreeSavedStateRegistryOwner())
            addView(
                view,
                FrameLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.WRAP_CONTENT,
                ),
            )
        }
    private val popup =
        PopupWindow(context, null, android.R.attr.popupMenuStyle).apply {
            enterTransition = null
            exitTransition = null
            windowLayoutType = WindowManager.LayoutParams.TYPE_APPLICATION_SUB_PANEL
            overlapAnchor = false
            inputMethodMode = PopupWindow.INPUT_METHOD_NOT_NEEDED
            contentView = content
            isFocusable = true
            isOutsideTouchable = true
        }

    fun action(title: String, run: () -> Unit) = action(title, 0, null, run)

    fun action(title: String, icon: Int, blocked: String?, run: () -> Unit) {
        entries.add(
            OverflowRow(
                title,
                OverflowRowKind.ACTION,
                icon,
                blocked = blocked,
                activate = { finish(blocked, run) },
            )
        )
    }

    fun toggle(title: String, checked: Boolean, blocked: String?, change: (Boolean) -> Unit) {
        val index = entries.size
        entries.add(
            OverflowRow(
                title,
                OverflowRowKind.TOGGLE,
                blocked = blocked,
                checked = checked,
                change = { next ->
                    if (blocked == null && completion.open()) {
                        entries[index] = entries[index].copy(checked = next)
                        displayed = entries.toList()
                        change(next)
                    }
                },
            )
        )
    }

    fun choice(title: String, selected: Boolean, choose: (() -> Unit)?) =
        choice(title, selected, 0, FactoryStyle.TEXT, choose)

    fun choice(title: String, selected: Boolean, icon: Int, color: Int, choose: (() -> Unit)?) {
        val blocked = if (choose == null) context.getString(R.string.phase_idle) else null
        entries.add(
            OverflowRow(
                title,
                OverflowRowKind.CHOICE,
                icon,
                color,
                blocked,
                selected,
                activate = { if (choose != null) finish(blocked, choose) },
            )
        )
    }

    fun submenu(title: String, parent: (OverflowMenu) -> Unit, children: (OverflowMenu) -> Unit) {
        entries.add(
            OverflowRow(
                title,
                OverflowRowKind.SUBMENU,
                R.drawable.ic_caret_right,
                activate = {
                    if (completion.open()) {
                        entries.clear()
                        actionPage("Zurück") {
                            entries.clear()
                            parent(this)
                            show()
                        }
                        children(this)
                        show()
                    }
                },
            )
        )
    }

    private fun actionPage(title: String, run: () -> Unit) {
        entries.add(OverflowRow(title, OverflowRowKind.ACTION, activate = run))
    }

    private fun finish(blocked: String?, run: () -> Unit) {
        if (blocked != null || !completion.claim()) return
        popup.dismiss()
        run()
    }

    private fun show() {
        val visible = Rect().also(anchor::getWindowVisibleDisplayFrame)
        val padding = Rect().also { popup.background?.getPadding(it) }
        val width =
            maxOf(
                1,
                minOf(visible.width(), maxOf(FactoryStyle.dp(context, 320), visible.width() / 2)),
            )
        val position = IntArray(2).also(anchor::getLocationOnScreen)
        val right =
            position[0] + (bounds?.let { (it.left + it.right) / 2 } ?: (anchor.width / 2)) >=
                visible.centerX()
        val offset =
            bounds?.offsets(anchor.width, anchor.height, right, padding.top) ?: (0 to -padding.top)
        maxHeight =
            maxOf(1, popup.getMaxAvailableHeight(anchor, offset.second)) /
                context.resources.displayMetrics.density
        displayed = entries.toList()
        page++
        if (popup.isShowing)
            popup.update(
                anchor,
                offset.first,
                offset.second,
                width,
                ViewGroup.LayoutParams.WRAP_CONTENT,
            )
        else {
            popup.width = width
            popup.height = ViewGroup.LayoutParams.WRAP_CONTENT
            val rtl = anchor.layoutDirection == View.LAYOUT_DIRECTION_RTL
            popup.showAsDropDown(
                anchor,
                offset.first,
                offset.second,
                if (right != rtl) Gravity.END else Gravity.START,
            )
        }
    }

    companion object {
        fun bind(anchor: NavigationActionView, populate: (OverflowMenu) -> Unit) {
            anchor.action = { open(anchor, populate) }
        }

        fun open(anchor: View, populate: (OverflowMenu) -> Unit) = open(anchor, populate, null)

        fun open(anchor: View, populate: (OverflowMenu) -> Unit, bounds: OverflowAnchorBounds?) {
            if (!anchor.isAttachedToWindow) return
            val menu = OverflowMenu(anchor, bounds)
            populate(menu)
            val detach =
                object : View.OnAttachStateChangeListener {
                    override fun onViewAttachedToWindow(view: View) = Unit

                    override fun onViewDetachedFromWindow(view: View) {
                        menu.popup.dismiss()
                    }
                }
            menu.popup.setOnDismissListener {
                menu.completion.close()
                anchor.removeOnAttachStateChangeListener(detach)
            }
            menu.show()
            if (menu.popup.isShowing) anchor.addOnAttachStateChangeListener(detach)
        }
    }
}

@Composable
internal fun OverflowScreen(rows: List<OverflowRow>, maxHeight: Float) {
    Surface {
        Column(
            Modifier.fillMaxWidth()
                .heightIn(max = maxHeight.dp)
                .verticalScroll(rememberScrollState())
        ) {
            rows.forEach { OverflowControl(it) }
        }
    }
}

@Composable
private fun OverflowControl(row: OverflowRow) {
    ActionHelp(row.title, row.blocked) {
        val enabled = row.blocked == null
        val action =
            when (row.kind) {
                OverflowRowKind.CHOICE ->
                    Modifier.selectable(
                        row.checked,
                        enabled = enabled,
                        role = Role.RadioButton,
                        onClick = row.activate,
                    )
                OverflowRowKind.TOGGLE ->
                    Modifier.toggleable(
                        row.checked,
                        enabled = enabled,
                        role = Role.Checkbox,
                        onValueChange = row.change,
                    )
                else -> Modifier.clickable(enabled, onClick = row.activate)
            }
        Row(
            Modifier.fillMaxWidth()
                .heightIn(min = 48.dp)
                .then(action)
                .semantics { row.blocked?.let { stateDescription = it } }
                .padding(horizontal = 16.dp, vertical = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            if (row.kind == OverflowRowKind.TOGGLE) Checkbox(row.checked, null, enabled = enabled)
            if (row.kind == OverflowRowKind.CHOICE)
                RadioButton(row.checked, null, enabled = enabled)
            if (row.icon != 0 && row.kind != OverflowRowKind.SUBMENU)
                Icon(
                    painterResource(row.icon),
                    null,
                    Modifier.size(24.dp),
                    tint = Color(row.color).copy(alpha = if (enabled) 1f else .5f),
                )
            Text(
                row.title,
                Modifier.weight(1f),
                color = Color(FactoryStyle.TEXT).copy(alpha = if (enabled) 1f else .5f),
            )
            if (row.kind == OverflowRowKind.SUBMENU)
                Icon(painterResource(row.icon), null, Modifier.size(16.dp))
        }
    }
}
