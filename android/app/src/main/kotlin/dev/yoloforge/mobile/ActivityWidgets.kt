package dev.yoloforge.mobile

import android.view.View
import android.widget.LinearLayout
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.HorizontalDivider
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.yoloforge.mobile.ModelLabels.label
import dev.yoloforge.mobile.PromptDelivery.target

internal fun MainActivity.dismissFlyout() {
    val drawer = flyout
    if (drawer == null || flyoutClosing) return
    flyoutClosing = true
    val panel = drawer.getChildAt(0)
    val direction = if (frame.getLayoutDirection() == View.LAYOUT_DIRECTION_RTL) 1 else -1
    panel.animate().translationX((direction * panel.getWidth()).toFloat()).setDuration(180).start()
    drawer
        .animate()
        .alpha(0f)
        .setDuration(180)
        .withEndAction { if (flyout === drawer) closeFlyout() }
        .start()
}

internal fun MainActivity.closeFlyout() {
    if (flyout == null) return
    flyout!!.animate().cancel()
    flyout!!.getChildAt(0).animate().cancel()
    frame.removeView(flyout)
    flyout = null
    connectionHeader = null
    releasesMenuRow = null
    agentsMenuRow = null
    intentsMenuRow = null
    directsMenuRow = null
    syncMenuRow = null
    flyoutClosing = false
    backNavigation.drawer(false)
    surface.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_AUTO)
}

internal fun MainActivity.sectionLabel(
    rows: LinearLayout,
    title: String?,
    separated: Boolean = false,
) {
    collectionContent(rows, listOf(title.orEmpty())) {
        Column {
            if (separated) {
                HorizontalDivider(
                    modifier = androidx.compose.ui.Modifier.padding(top = 16.dp, bottom = 1.dp),
                    thickness = 1.dp,
                    color = androidx.compose.ui.graphics.Color(FactoryStyle.LINE),
                )
            }
            androidx.compose.material3.Text(
                title.orEmpty(),
                androidx.compose.ui.Modifier.padding(top = 9.dp, bottom = 6.dp),
                color = androidx.compose.ui.graphics.Color(FactoryStyle.MUTED),
                fontSize = 12.sp,
            )
        }
    }
}

internal fun MainActivity.navigationRow(
    rows: LinearLayout,
    resource: Int,
    title: String?,
    selected: Boolean,
    count: Int,
    action: () -> Unit,
) {
    navigationRow(rows, resource, title, selected, count, FactoryStyle.AMBER, action)
}

internal fun MainActivity.navigationRow(
    rows: LinearLayout,
    resource: Int,
    title: String?,
    selected: Boolean,
    count: Int,
    countColor: Int,
    action: () -> Unit,
): NavigationRowView {
    val view = NavigationRowView(this)
    view.item =
        NavigationItem(title.orEmpty(), resource, selected, count = count, countColor = countColor)
    view.open = {
        closeFlyout()
        action()
    }
    addControl(rows, view, true)
    return view
}

internal fun MainActivity.navigationIcon(
    parent: LinearLayout,
    icon: Int,
    label: String,
    blocked: String? = null,
    action: () -> Unit,
): NavigationActionView =
    iconButton(parent, icon, label, null).also {
        it.blocked = blocked
        it.action = action
    }

internal fun MainActivity.text(value: String?) {
    if (value == null || value.isEmpty()) return
    collectionContent(labels = listOf(value)) {
        androidx.compose.foundation.layout.Box(
            androidx.compose.ui.Modifier.padding(vertical = 5.dp)
        ) {
            IntentLiteralScreen(value)
        }
    }
}

internal fun MainActivity.addControl(target: LinearLayout, view: View?, full: Boolean) {
    val params = LinearLayout.LayoutParams(if (full) -1 else -2, -2)
    params.bottomMargin = dp(6)
    target.addView(view, params)
}

internal fun MainActivity.button(label: String?, action: () -> Unit) {
    button(page, label, action)
}

internal fun MainActivity.button(
    target: LinearLayout,
    label: String?,
    action: () -> Unit,
    running: Boolean = false,
) {
    collectionContent(target, listOf(label.orEmpty())) {
        ConversationActionScreen(label.orEmpty(), null, false, running, action)
    }
}
