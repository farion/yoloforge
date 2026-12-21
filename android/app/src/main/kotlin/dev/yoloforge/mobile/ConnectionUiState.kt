package dev.yoloforge.mobile

/** Immutable presentation data; no JSON, credentials, I/O or Android Views. */
internal data class ConnectionUiState(
    val endpoint: String = "",
    val caption: String = "Nicht verbunden",
    val color: Int = FactoryStyle.MUTED,
    val active: Boolean = false,
    val internet: Boolean = false,
    val serverVersion: String = "",
    val pendingCount: Int? = null,
    val role: String? = null,
)

internal data class ConnectionDetails(
    val pendingCount: Int?,
    val role: String?,
)

/** A source represents one authenticated client, not just one server address. */
internal interface ConnectionDetailsSource {
    val endpoint: String
    fun read(): ConnectionDetails
}
