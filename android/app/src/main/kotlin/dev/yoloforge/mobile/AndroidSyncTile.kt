package dev.yoloforge.mobile

import androidx.compose.runtime.Composable
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource

internal fun SyncStatus.icon() =
    when (this) {
        SyncStatus.LOCAL_CHANGES,
        SyncStatus.CHECKOUT_CHANGES,
        SyncStatus.AUTO_SUBMIT -> R.drawable.ic_box_arrow_up
        SyncStatus.CHECKOUT_WAITING,
        SyncStatus.CHECKOUT_OFFLINE,
        SyncStatus.QUEUED,
        SyncStatus.INTEGRATION_WAITING,
        SyncStatus.LOCAL_BEHIND,
        SyncStatus.CONNECTION_WAITING -> R.drawable.ic_clock
        else -> FactoryStyle.statusIcon(color())
    }

@Composable
internal fun SyncTileScreen(tile: SyncTile) {
    SyncTileScreen(tile, painterResource(tile.status.icon()), workMotionEnabled()) {
        stringResource(R.string.local_copy_countdown, it)
    }
}
