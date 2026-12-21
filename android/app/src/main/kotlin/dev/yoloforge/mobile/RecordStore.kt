package dev.yoloforge.mobile

import org.json.JSONObject

/** Storage boundary; callers never replace a failed durable write with an in-memory success. */
internal interface RecordStore {
    @Throws(Exception::class)
    fun get(name: String): JSONObject?

    @Throws(Exception::class)
    fun put(name: String, value: JSONObject?)
}
