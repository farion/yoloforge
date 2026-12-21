package dev.yoloforge.mobile

/** A delivery transport must return the actual receipt, not a local success assumption. */
internal interface OutboxTransport {
    val endpoint: String

    @Throws(Exception::class)
    fun exchange(method: String, path: String, body: Any?): Any
}
