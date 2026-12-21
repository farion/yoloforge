package dev.yoloforge.mobile

import dev.yoloforge.mobile.Api.HttpFailure
import dev.yoloforge.mobile.Api.ViewReader
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject
import java.io.IOException
import java.util.Locale
import java.util.function.Function
import java.util.function.Predicate
import kotlin.math.max


internal fun Infrastructure.projectResourceFacts(
    facts: List<String>,
    usage: JSONObject?,
    online: Boolean
): List<String> {
    if (usage == null) return facts
    val result: MutableList<String> = ArrayList<String>(facts)
    if (!online) {
        result.add("RAM: Stand veraltet")
        return result
    }
    val total = usage.optLong("process_memory_bytes", -1)
    val own = if (usage.isNull("own_process_memory_bytes")) -1 else usage.optLong(
        "own_process_memory_bytes",
        -1
    )
    if (total < 0 || own > total) {
        result.add("RAM: nicht verfügbar")
        return result
    }
    result.add(
        "CPU " + cpuText(usage, "process_cpu_percent") + " · Host " + cpuText(
            usage,
            "host_cpu_percent"
        )
    )
    result.add(String.format(Locale.ROOT, "RAM %.0f MiB", total / (1024.0 * 1024)))
    result.add(
        "Host-RAM: " + memoryValue(usage, "host_memory_used_bytes") + " / " +
                memoryValue(usage, "host_memory_total_bytes")
    )
    return result
}

internal fun Infrastructure.projectCpuText(usage: JSONObject, field: String?): String {
    return if (usage.isNull(field)) "—" else String.format(
        Locale.ROOT,
        "%.0f %%",
        usage.optDouble(field)
    )
}

internal fun Infrastructure.projectMemoryValue(usage: JSONObject, field: String?): String {
    return if (usage.isNull(field)) "—" else memoryText(usage.optLong(field))
}

internal fun Infrastructure.projectMemoryText(bytes: Long): String {
    return if (bytes >= 1024L * 1024 * 1024) String.format(
        Locale.ROOT,
        "%.1f GiB",
        bytes / (1024.0 * 1024 * 1024)
    ) else String.format(Locale.ROOT, "%.0f MiB", bytes / (1024.0 * 1024))
}
