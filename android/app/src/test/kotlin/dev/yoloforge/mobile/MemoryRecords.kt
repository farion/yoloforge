package dev.yoloforge.mobile

import org.json.JSONObject

/** Mirrors durable JSON serialization, rather than sharing mutable JSONObject instances. */
internal class MemoryRecords : RecordStore {
    val records = mutableMapOf<String, String>()
    var failWrite = false

    override fun get(name: String): JSONObject? = records[name]?.let(::JSONObject)

    override fun put(name: String, value: JSONObject?) {
        if (failWrite) throw java.io.IOException("storage unavailable")
        if (value == null) records.remove(name) else records[name] = value.toString()
    }
}
