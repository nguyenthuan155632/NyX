package dev.nyx.android.link

import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonObjectBuilder
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonArray
import kotlinx.serialization.json.putJsonObject

/** What the person can do to a Council from the phone, as the rules on the Mac read it. */
object CouncilDo {
    val pause: JsonElement = JsonPrimitive("pause")
    val resume: JsonElement = JsonPrimitive("resume")
    val challenge: JsonElement = JsonPrimitive("challenge")

    /** All of it, or one point. */
    fun freeze(decision: String?, on: Boolean) = act("freeze") { put("decision", decision); put("on", on) }

    /** Waking is allowed on the Mac only, and can be taken back from here. */
    val noMoreWaking = act("wakes") { put("allowed", false); put("limit", JsonNull); put("seats", JsonNull) }

    /** Decides for or against the wording that [row] has. */
    fun rule(row: CouncilRow, yes: Boolean, why: String) = act("rule") { put("decision", row.id); revision(row); put("yes", yes); put("why", why) }
    fun confirm(row: CouncilRow) = act("confirm") { put("decision", row.id); revision(row) }
    fun reword(row: CouncilRow, text: String) = act("reword") {
        put("decision", row.id)
        revision(row)
        putJsonObject("wording") { put("text", text) }
        put("title", JsonNull)
        putJsonArray("parents") {}
        put("idea", JsonNull)
    }

    /** Only the plan with this whole hash. */
    fun approve(plan: String) = act("approve") { put("plan", plan); putJsonArray("without") {} }
    fun later(decision: String) = act("later") { put("decision", decision) }
    fun wantEvidence(decision: String) = act("want_evidence") { put("decision", decision) }
    fun thirdIdea(decision: String) = act("third_idea") { put("decision", decision) }
    fun reopen(decision: String, why: String) = act("reopen") { put("decision", decision); put("why", why); putJsonArray("refs") {} }

    /** To both. */
    fun say(about: String?, text: String) = act("say") { if (about != null) put("about", about); put("text", text) }

    /** To one of them. The other is not told. */
    fun whisper(to: String, about: String?, text: String) = act("whisper") { put("to", to); put("text", text); put("about", about) }

    /** Each answers without seeing what the other says. An empty list means both. */
    fun askSealed(about: String?, question: String) = act("ask_sealed") {
        put("asks", "opinion")
        put("about", about)
        put("question", question)
        putJsonArray("from") {}
        put("opens", "all_in")
    }

    fun vouch(id: String, yes: Boolean) = act("vouch") { put("id", id); put("yes", yes) }
    fun reveal(envelope: String) = act("reveal") { put("envelope", envelope); putJsonObject("hold_back") {} }
    fun detach(seat: String) = act("detach") { put("seat", seat) }
    fun replace(seat: String, agent: String) = act("replace") { put("seat", seat); put("agent", agent) }
    fun land(joined: CouncilJoined, how: String) = act("land") {
        put("commit", joined.commit)
        put("target", joined.target)
        put("tip", joined.tip)
        put("how", how)
    }

    /** What an act is, as its name on the Mac. */
    fun name(what: JsonElement): String = (what as? JsonPrimitive)?.contentOrNull ?: (what as? JsonObject)?.keys?.firstOrNull().orEmpty()

    /** A word or a text that belongs to an act. */
    fun part(what: JsonElement, part: String): String? =
        (((what as? JsonObject)?.values?.firstOrNull() as? JsonObject)?.get(part) as? JsonPrimitive)?.contentOrNull

    /** The words of a [reword]. */
    fun wording(what: JsonElement): String? =
        ((((what as? JsonObject)?.get("reword") as? JsonObject)?.get("wording") as? JsonObject)?.get("text") as? JsonPrimitive)?.contentOrNull

    private fun act(name: String, with: JsonObjectBuilder.() -> Unit): JsonElement = buildJsonObject { putJsonObject(name, with) }

    private fun JsonObjectBuilder.revision(row: CouncilRow) = putJsonObject("revision") { put("n", row.n.takeIf { it > 0 }); put("hash", row.hash) }
}
