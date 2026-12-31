package dev.yoloforge.mobile

import org.junit.Assert.assertEquals
import org.junit.Test

class SyncTileIconTest {
    @Test
    fun automaticTakeoverDoesNotHideLocalChangesIcon() {
        for (due in listOf(null, 272_000L)) {
            val tile =
                SyncTile(
                    "Desktop",
                    "/checkout",
                    SyncStatus.LOCAL_CHANGES,
                    "",
                    "",
                    autoSubmitAtMs = due,
                )
            assertEquals(R.drawable.ic_box_arrow_up, tile.status.icon())
            val waiting = tile.copy(status = SyncStatus.INTEGRATION_WAITING)
            assertEquals(R.drawable.ic_clock, waiting.status.icon())
        }
    }
}
