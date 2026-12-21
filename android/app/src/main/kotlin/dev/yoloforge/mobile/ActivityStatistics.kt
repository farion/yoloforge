package dev.yoloforge.mobile

import android.widget.LinearLayout

internal fun MainActivity.statisticsButton(header: LinearLayout, kind: String, id: String) {
    val button = iconButton(header, R.drawable.ic_chart_line, "Statistik", Runnable {
        try {
            statisticsDialog?.close()
            statisticsDialog = StatisticsDialog(this, kind, id, api())
        } catch (error: Exception) {
            toast(error.message)
        }
    })
    button.blocked = if (online) null else "Keine Verbindung zur Factory."
}
