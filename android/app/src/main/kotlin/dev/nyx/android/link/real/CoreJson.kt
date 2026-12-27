package dev.nyx.android.link.real

import dev.nyx.android.link.WorkspaceJson
import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.decodeFromJsonElement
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

    fun done(text: String?): Answer<Unit> = answerOf(text) {}

    fun event(text: String): Event = try {
        json.decodeFromString<Event>(text)
    } catch (e: IllegalArgumentException) {
        // Not the message of the exception: it quotes what is on the screen of the Mac.
        Event.Closed("the Mac sent something this app does not understand")
    }

    fun <T> answerOf(text: String?, read: (JsonObject) -> T): Answer<T> = try {
        val answer = json.parseToJsonElement(text ?: throw SerializationException("nothing")).jsonObject
        if (answer["ok"]?.jsonPrimitive?.booleanOrNull == true) {
            Answer.Ok(read(answer))
        } else {
            Answer.Failed(json.decodeFromJsonElement(answer.getValue("error")))
        }
    } catch (e: IllegalArgumentException) {
        unreadable()
    } catch (e: NoSuchElementException) {
        unreadable()
    }

    private fun unreadable() = Answer.Failed(CoreError(CoreError.OTHER, "something went wrong inside the app"))
}
