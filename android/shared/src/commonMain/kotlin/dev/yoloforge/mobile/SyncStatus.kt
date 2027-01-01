package dev.yoloforge.mobile

import dev.yoloforge.mobile.FactoryColors.AMBER
import dev.yoloforge.mobile.FactoryColors.BLUE
import dev.yoloforge.mobile.FactoryColors.GREEN
import dev.yoloforge.mobile.FactoryColors.MUTED
import dev.yoloforge.mobile.FactoryColors.PURPLE
import dev.yoloforge.mobile.FactoryColors.RED

fun syncConfirmations(
    head: String,
    copies: List<SyncTile>,
    runners: Collection<SyncTile>,
): String? {
    if (head.isEmpty()) return null
    val total = copies.size + runners.size
    val confirmed =
        (copies.asSequence() + runners.asSequence()).count {
            it.status == SyncStatus.CURRENT && it.commit == head
        }
    return if (confirmed < total) "Factory-Stand bestätigt: $confirmed von $total Zielen" else null
}

class CheckoutReport(
    val phase: String,
    val error: String,
    val pending: Boolean,
    val autoSubmitAtMs: Long?,
) {
    val checkoutStatus: SyncStatus
        get() =
            when {
                phase == "waiting" && error.isNotEmpty() -> SyncStatus.CONNECTION_WAITING
                error.isNotEmpty() || phase == "unavailable" -> SyncStatus.UNAVAILABLE
                phase == "local_changes" ->
                    if (autoSubmitAtMs == null) SyncStatus.CHECKOUT_CHANGES
                    else SyncStatus.AUTO_SUBMIT
                phase == "current" -> SyncStatus.CURRENT
                phase == "syncing" -> SyncStatus.RUNNING
                else -> SyncStatus.CHECKOUT_WAITING
            }

    fun status(base: SyncStatus?, connected: Boolean): SyncStatus =
        when {
            !connected -> SyncStatus.CHECKOUT_OFFLINE
            base == SyncStatus.RETRYING -> SyncStatus.RETRYING
            checkoutStatus == SyncStatus.CONNECTION_WAITING -> SyncStatus.CONNECTION_WAITING
            error.isNotEmpty() -> SyncStatus.RETRYING
            base == SyncStatus.RUNNING || phase == "syncing" -> SyncStatus.RUNNING
            base == SyncStatus.QUEUED || pending -> SyncStatus.QUEUED
            phase == "current" && base != null -> base
            else -> checkoutStatus
        }
}

/** Connected targets and actual Sync integrations participate; candidate validation does not. */
fun syncSummary(hasHead: Boolean, conflict: Boolean, targets: Set<SyncStatus>): SyncStatus =
    when {
        SyncStatus.RUNNING in targets -> SyncStatus.RUNNING
        conflict || SyncStatus.RETRYING in targets || SyncStatus.UNAVAILABLE in targets ->
            SyncStatus.RETRYING
        SyncStatus.CONNECTION_WAITING in targets -> SyncStatus.CONNECTION_WAITING
        SyncStatus.QUEUED in targets -> SyncStatus.QUEUED
        SyncStatus.INTEGRATION_WAITING in targets -> SyncStatus.INTEGRATION_WAITING
        SyncStatus.LOCAL_CHANGES in targets || SyncStatus.CHECKOUT_CHANGES in targets ->
            SyncStatus.LOCAL_CHANGES
        SyncStatus.AUTO_SUBMIT in targets -> SyncStatus.AUTO_SUBMIT
        SyncStatus.CHECKOUT_WAITING in targets -> SyncStatus.CHECKOUT_WAITING
        SyncStatus.UNKNOWN in targets -> SyncStatus.UNKNOWN
        SyncStatus.LOCAL_BEHIND in targets -> SyncStatus.LOCAL_BEHIND
        hasHead && targets.all { it == SyncStatus.CURRENT } -> SyncStatus.CURRENT
        else -> SyncStatus.UNKNOWN
    }

enum class SyncStatus(val label: String) {
    NEEDS_INPUT("Nutzeraktion für Sync erforderlich"),
    RETRYING("Synchronisation blockiert"),
    RUNNING("Sync läuft"),
    CURRENT("Synchron"),
    OFFLINE("Offline · Warte auf Verbindung"),
    COPY_OFFLINE("Warte auf Sync · GUI offline"),
    QUEUED("Warte auf Runner-Start"),
    UNKNOWN("Kein Sync-Status vorhanden"),
    LOCAL_CHANGES("Lokale Änderungen vorhanden"),
    AUTO_SUBMIT("Lokale Änderungen vorhanden"),
    LOCAL_BEHIND("Lokale Kopie nicht synchron"),
    CHECK_FAILED("Integrationsprüfung fehlgeschlagen"),
    INTEGRATION_WAITING("Warte auf Integration"),
    CONNECTION_WAITING("Warte auf Verbindung"),
    UNAVAILABLE("Lokale Kopie nicht verfügbar"),
    CHECKOUT_WAITING("Warte auf Git-Rückmeldung"),
    CHECKOUT_CHANGES("Lokale Änderungen vorhanden"),
    CHECKOUT_OFFLINE("Synchronisation wartet auf Runner-Verbindung");

    fun runnerLabel() = if (this == OFFLINE || this == CHECKOUT_OFFLINE) "Offline" else label

    fun color(): Int =
        when (this) {
            CURRENT -> GREEN
            AUTO_SUBMIT,
            RUNNING,
            QUEUED,
            LOCAL_BEHIND,
            INTEGRATION_WAITING,
            CHECKOUT_WAITING,
            CONNECTION_WAITING -> BLUE
            RETRYING,
            UNAVAILABLE,
            CHECK_FAILED -> RED
            LOCAL_CHANGES,
            CHECKOUT_CHANGES -> AMBER
            NEEDS_INPUT -> PURPLE
            UNKNOWN,
            COPY_OFFLINE,
            OFFLINE,
            CHECKOUT_OFFLINE -> MUTED
        }
}
