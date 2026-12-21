package dev.yoloforge.mobile

import java.math.BigInteger
import java.time.DateTimeException
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.temporal.ChronoUnit
import org.json.JSONObject

/** Project archive totals, not provider quota or billing estimates. */
internal object ProjectUsage {
    private val maximum = BigInteger("18446744073709551615")

    fun interface Reader {
        @Throws(Exception::class)
        fun read(path: String): JSONObject
    }

    data class Read(private val summary: Summary?, private val error: String?) {
        fun summary(): Summary? = summary
        fun error(): String? = error
    }

    data class Summary(
        private val recorded: Boolean,
        private val total: BigInteger,
        private val since: LocalDate?,
        private val projectCreation: Boolean,
        private val average: BigInteger?,
    ) {
        fun recorded(): Boolean = recorded
        fun total(): BigInteger = total
        fun since(): LocalDate? = since
        fun projectCreation(): Boolean = projectCreation
        fun average(): BigInteger? = average

        fun text(): String {
            if (!recorded) return "Noch kein Tokenverbrauch erfasst."
            return "Tokens insgesamt\n${count(total)}\n\n" +
                (if (projectCreation) "Berechnet seit Projektanlage" else "Erfasst seit") + "\n" +
                (since?.format(DateTimeFormatter.ofPattern("dd.MM.yyyy")) ?: "Unbekannt") + "\n\n" +
                "Durchschnitt pro Tag\n" + (average?.let { "${count(it)} Tokens" } ?: "Nicht verfügbar")
        }
    }

    @JvmStatic
    fun read(reader: Reader, id: String, created: Long, today: LocalDate): Read {
        val report = try {
            reader.read("/v1/projects/$id/usage")
        } catch (failure: Exception) {
            return Read(null, "Verbrauch konnte nicht geladen werden: ${cause(failure)}")
        }
        return try {
            require(id == report.getString("project_id")) { "project_id stimmt nicht überein" }
            Read(summarize(report, created, today), null)
        } catch (failure: Exception) {
            Read(null, "Verbrauch konnte nicht ausgewertet werden: ${cause(failure)}")
        }
    }

    @JvmStatic
    @Throws(Exception::class)
    fun summarize(report: JSONObject, created: Long, today: LocalDate): Summary {
        val groups = report.getJSONArray("groups")
        var total = BigInteger.ZERO
        var recorded = false
        for (i in 0 until groups.length()) {
            val group = groups.getJSONObject(i)
            val messages = counter(group, "assistant_messages")
            val missing = counter(group, "messages_missing_tokens")
            require(missing <= messages) { "messages_missing_tokens > assistant_messages" }
            recorded = recorded || messages > missing
            val tokens = group.getJSONObject("tokens")
            total = total.add(counter(tokens, "input")).add(counter(tokens, "output"))
        }
        val observed = if (report.isNull("first_observed_unix_ms")) null
            else date(counter(report, "first_observed_unix_ms"), today)
        val creation = if (created > 0) date(BigInteger.valueOf(created), today) else null
        val start = observed ?: creation
        val days = start?.let { BigInteger.valueOf(ChronoUnit.DAYS.between(it, today) + 1) }
        val average = days?.let { total.add(it.divide(BigInteger.valueOf(2))).divide(it) }
        return Summary(recorded, total, start, observed == null && creation != null, average)
    }

    private fun counter(value: JSONObject, key: String): BigInteger {
        val raw = value.get(key).toString()
        require(raw.matches(Regex("[0-9]+"))) { "Ungültiger Zähler: $key" }
        val parsed = BigInteger(raw)
        require(parsed <= maximum) { "Zählerüberlauf: $key" }
        return parsed
    }

    private fun date(ms: BigInteger, today: LocalDate): LocalDate? = try {
        Instant.ofEpochMilli(ms.longValueExact()).atZone(ZoneId.systemDefault()).toLocalDate()
            .takeUnless { it.isAfter(today) }
    } catch (_: ArithmeticException) {
        null
    } catch (_: DateTimeException) {
        null
    }

    @JvmStatic
    fun count(value: BigInteger): String = value.toString().replace(Regex("\\B(?=(\\d{3})+(?!\\d))"), ".")

    private fun cause(failure: Exception): String = failure.message ?: failure.javaClass.simpleName
}
