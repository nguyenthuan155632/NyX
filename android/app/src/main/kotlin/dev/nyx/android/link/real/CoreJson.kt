package dev.nyx.android.link.real

import dev.nyx.android.link.WorkspaceJson
import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.decodeFromJsonElement
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

/** The JSON that goes to the library and comes from it. */
internal object CoreJson {
    private val json = WorkspaceJson

    fun write(addrs: List<String>): String = json.encodeToString(addrs)

    fun write(credentials: Credentials): String = json.encodeToString(credentials)

    fun write(request: Request): String = json.encodeToString(request)

    /** What a call gave back: `{"ok":true,…}` or `{"ok":false,"error":{…}}`. */
    inline fun <reified T> answer(text: String?): Answer<T> = answerOf(text) { json.decodeFromJsonElement<T>(it) }

    fun writeAll(requests: List<Request>): String = json.encodeToString(requests)

    /** The reply to a request. */
    fun reply(text: String?): Answer<JsonElement> = answerOf(text, ::result)

    /** The replies to [count] requests. What keeps all of them from being asked is the answer to each. */
    fun replies(text: String?, count: Int): List<Answer<JsonElement>> {
        val all = answerOf(text) { it.getValue("answers").jsonArray.map { answer -> read(answer, ::result) } }
        return when (all) {
            is Answer.Ok -> if (all.value.size == count) all.value else List(count) { unreadable() }
            is Answer.Failed -> List(count) { all }
        }
    }

    private fun result(answer: JsonObject): JsonElement = answer["result"] ?: JsonNull

    inline fun <reified T> read(result: JsonElement): T = json.decodeFromJsonElement(result)

    /** An event that cannot be read is passed over, like one this app does not know, unless it is no JSON at all. */
    fun event(text: String): Event = try {
        val event = json.parseToJsonElement(text)
        try {
            json.decodeFromJsonElement<Event>(event)
        } catch (e: IllegalArgumentException) {
            Event.Unknown
        }
    } catch (e: SerializationException) {
        // Not the message of the exception: it quotes what is on the screen of the Mac.
        Event.Closed("the Mac sent something this app does not understand")
    }

    fun <T> answerOf(text: String?, read: (JsonObject) -> T): Answer<T> = try {
        read(json.parseToJsonElement(text ?: throw SerializationException("nothing")), read)
    } catch (e: IllegalArgumentException) {
        unreadable()
    } catch (e: NoSuchElementException) {
        unreadable()
    }

    private fun <T> read(json: JsonElement, read: (JsonObject) -> T): Answer<T> {
        val answer = json.jsonObject
        val ok = answer["ok"]?.jsonPrimitive?.booleanOrNull == true
        return if (ok) Answer.Ok(read(answer)) else Answer.Failed(this.json.decodeFromJsonElement(answer.getValue("error")))
    }

    private fun unreadable() = Answer.Failed(CoreError(CoreError.OTHER, "something went wrong inside the app"))
}
