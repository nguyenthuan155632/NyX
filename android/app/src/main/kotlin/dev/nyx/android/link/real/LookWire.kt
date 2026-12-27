package dev.nyx.android.link.real

import dev.nyx.android.link.LookAct
import dev.nyx.android.link.LookOffer
import dev.nyx.android.link.LookShot
import dev.nyx.android.link.LookTarget
import dev.nyx.android.link.PictureData
import kotlinx.serialization.Serializable
import java.util.Base64

/** A picture as the Mac writes it. */
@Serializable
internal class WireShot(val mime: String, val data: String, val width: Int, val height: Int) {
    /** Throws an [IllegalArgumentException] when it is not what it should be. */
    fun picture() = PictureData(Base64.getDecoder().decode(data), mime)

    fun shot() = LookShot(picture(), width, height)
}

/** One of the things to look at. A newer Mac may have a [type] that this app does not know. */
@Serializable
internal class WireOffer(
    val type: String,
    val id: Long,
    val title: String = "",
    val name: String = "",
    val kind: String? = null,
    val width: Int? = null,
    val height: Int? = null,
    /** Not every NyX tells it. */
    val url: String? = null,
) {
    fun offer(): LookOffer? = when (type) {
        "pane" -> LookOffer(LookTarget(LookTarget.Kind.Pane, id), title.plainName(), isWeb = kind == "web", address = url)
        "window" -> LookOffer(LookTarget(LookTarget.Kind.Window, id), title.plainName())
        "screen" -> LookOffer(LookTarget(LookTarget.Kind.Screen, id), name, width = width, height = height)
        else -> null
    }
}

/** What to ask for, one after the other. The Mac takes only so much text at a time. */
internal fun LookAct.requests(target: LookTarget): List<Request> = when (this) {
    is LookAct.Tap -> listOf(Request.LookTap(target, x.coerceIn(0f, 1f), y.coerceIn(0f, 1f)))
    is LookAct.Scroll -> listOf(Request.LookScroll(target, dx.coerceIn(-MOST_SCROLL, MOST_SCROLL), dy.coerceIn(-MOST_SCROLL, MOST_SCROLL)))
    is LookAct.Text -> text.pieces(MOST_TYPED).map { Request.LookText(target, it) }
    is LookAct.Press -> listOf(Request.LookPress(target, key))
    is LookAct.Go -> listOf(Request.LookGo(target, way))
}

private const val MOST_SCROLL = 10f

/** Characters. The Mac takes 4 KiB, and none has more than 3 bytes. */
private const val MOST_TYPED = 1_000
