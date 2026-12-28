package dev.yoloforge.mobile

import android.widget.LinearLayout

internal fun MainActivity.statisticsButton(header: LinearLayout, kind: String, id: String) {
    val button = iconButton(header, R.drawable.ic_chart_line, "Statistik", Runnable {
        openStatistics(kind, id)
    })
    button.blocked = if (online) null else "Keine Verbindung zur Factory."
}

internal fun MainActivity.statisticsMenu(menu: OverflowMenu, kind: String, id: String) {
    menu.action("Statistik", R.drawable.ic_chart_line,
        if (online) null else "Keine Verbindung zur Factory.",
        Runnable { openStatistics(kind, id) })
}

private fun MainActivity.openStatistics(kind: String, id: String) {
    try {
        statisticsDialog?.close()
        statisticsDialog = StatisticsDialog(this, kind, id, api())
    } catch (error: Exception) {
        toast(error.message)
    }
}
