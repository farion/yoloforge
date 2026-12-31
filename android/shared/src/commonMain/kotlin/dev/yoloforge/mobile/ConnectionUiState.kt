package dev.yoloforge.mobile

/** Immutable presentation data; no JSON, credentials, I/O or Android Views. */
data class ConnectionUiState(
    val endpoint: String = "",
    val caption: String = "Nicht verbunden",
    val color: Int = FactoryColors.MUTED,
    val active: Boolean = false,
    val internet: Boolean = false,
    val serverVersion: String = "",
    val pendingCount: Int? = null,
    val role: String? = null,
)

data class ConnectionDetails(val pendingCount: Int?, val role: String?)

/** A source represents one authenticated client, not just one server address. */
interface ConnectionDetailsSource<out Session : Any> {
    /** The client's identity, or null once the host no longer holds the client. */
    val session: Session?
    val endpoint: String

    suspend fun load(): ConnectionDetails
}
