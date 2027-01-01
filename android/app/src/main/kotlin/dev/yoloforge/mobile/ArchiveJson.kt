package dev.yoloforge.mobile

import com.google.gson.stream.JsonReader
import com.google.gson.stream.JsonToken
import io.ktor.client.statement.HttpResponse
import io.ktor.client.statement.bodyAsChannel
import io.ktor.utils.io.jvm.javaio.toInputStream
import java.io.FilterInputStream
import java.io.IOException
import java.io.InputStream
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.runInterruptible
import org.json.JSONArray
import org.json.JSONObject

/** Build the existing mutable archive model directly from the response, one token at a time. */
internal object ArchiveJson {
    suspend fun read(response: HttpResponse, limit: Int?): Any {
        val channel = response.bodyAsChannel()
        return runInterruptible(Dispatchers.IO) { read(channel.toInputStream(), limit) }
    }

    fun read(input: InputStream, limit: Int?): Any {
        val source =
            object : FilterInputStream(input) {
                var remaining = limit?.toLong() ?: Long.MAX_VALUE

                override fun read(b: ByteArray, off: Int, len: Int): Int {
                    ConversationArchiveTransport.checkCancelled()
                    val count = super.read(b, off, len)
                    if (count > remaining) throw IOException("Groessenlimit ueberschritten")
                    if (count > 0) remaining -= count
                    return count
                }
            }
        return JsonReader(source.reader()).use {
            val result = value(it, 0)
            check(it.peek() == JsonToken.END_DOCUMENT)
            result
        }
    }

    private fun value(reader: JsonReader, depth: Int): Any {
        check(depth <= 256) { "Archiv zu tief verschachtelt" }
        return when (reader.peek()) {
            JsonToken.BEGIN_OBJECT ->
                JSONObject().also {
                    reader.beginObject()
                    while (reader.hasNext()) it.put(reader.nextName(), value(reader, depth + 1))
                    reader.endObject()
                }
            JsonToken.BEGIN_ARRAY ->
                JSONArray().also {
                    reader.beginArray()
                    while (reader.hasNext()) it.put(value(reader, depth + 1))
                    reader.endArray()
                }
            JsonToken.NUMBER -> reader.nextString().let { it.toLongOrNull() ?: it.toDouble() }
            JsonToken.BOOLEAN -> reader.nextBoolean()
            JsonToken.NULL -> {
                reader.nextNull()
                JSONObject.NULL
            }
            else -> reader.nextString()
        }
    }
}
