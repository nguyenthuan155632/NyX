package dev.nyx.android.link.fake

import android.graphics.Color
import dev.nyx.android.link.LookAct
import dev.nyx.android.link.LookKey
import dev.nyx.android.link.LookWay

private const val TEAL = 0xFF3E7C74.toInt()
private const val CLAY = 0xFFB0713B.toInt()
private const val NIGHT = 0xFF22303C.toInt()

/** The page in the web pane of the sample, and what was done to it. All of it is seen in its picture. */
internal data class FakePage(
    /** When it began to load. */
    val loadedAt: Long,
    val tap: LookAct.Tap? = null,
    val scrolled: Float = 0f,
    val typed: String = "",
    /** The pages behind this one and before it are only numbers. */
    val place: Int = 0,
    val furthest: Int = 0,
) {
    fun after(act: LookAct, now: Long): FakePage = when (act) {
        is LookAct.Tap -> copy(tap = act)
        is LookAct.Scroll -> copy(scrolled = (scrolled + act.dy).coerceIn(0f, 1f), tap = null)
        is LookAct.Text -> copy(typed = (typed + act.text).takeLast(28))
        is LookAct.Press -> when (act.key) {
            LookKey.Backspace -> copy(typed = typed.dropLast(1))
            LookKey.Enter -> FakePage(now, place = place + 1, furthest = place + 1)
            else -> this
        }
        is LookAct.Go -> when (act.way) {
            LookWay.Reload -> FakePage(now, place = place, furthest = furthest)
            LookWay.Back -> if (place > 0) FakePage(now, place = place - 1, furthest = furthest) else this
            LookWay.Forward -> if (place < furthest) FakePage(now, place = place + 1, furthest = furthest) else this
        }
    }

    /** How much of it is there at [now], from 0 to 4. */
    fun loaded(now: Long): Int = ((now - loadedAt) / STEP_MS).toInt().coerceIn(0, 4)

    companion object {
        const val STEP_MS = 900L
        const val WIDTH = 1280
        const val HEIGHT = 1500
    }
}

/** The page as it is after [loaded] of its four steps. */
internal fun Pen.shop(page: FakePage, loaded: Int) {
    val width = FakePage.WIDTH.toFloat()
    val height = FakePage.HEIGHT.toFloat()
    box(0f, 0f, width, height, PAPER)
    within(0f, -page.scrolled * height * 0.4f, width, height * 1.4f) {
        words(if (page.place == 0) "Checkout" else "Order ${1000 + page.place}", 80f, 190f, 66f, if (loaded > 0) INK else SOFT)
        repeat(3) { row ->
            val y = 260f + row * 210f
            box(80f, y, width - 160f, 180f, Color.WHITE, 22f)
            box(110f, y + 30f, 120f, 120f, if (loaded > 1) listOf(TEAL, CLAY, INK)[row] else SOFT, 16f)
            if (loaded > 1) {
                words(listOf("Notebook", "Fountain pen", "Ink, 50 ml")[row], 270f, y + 82f, 38f)
                words(listOf("€ 14", "€ 48", "€ 19")[row], width - 230f, y + 105f, 38f)
                lines(270f, y + 112f, 360f, 1, 16f)
            } else {
                lines(270f, y + 60f, 520f, 2, 22f)
            }
        }
        box(80f, 920f, width - 160f, 110f, Color.WHITE, 22f)
        words(page.typed.ifEmpty { "Voucher" }, 120f, 990f, 38f, if (page.typed.isEmpty()) 0xFF7A8792.toInt() else INK)
        box(80f, 1080f, width - 160f, 130f, if (loaded > 2) TEAL else SOFT, 65f)
        if (loaded > 2) words("Pay € 81", width / 2 - 85f, 1162f, 46f, Color.WHITE)
        lines(80f, 1290f, width - 160f, 5, 22f)
    }
    box(0f, 0f, width, 100f, NIGHT)
    words("Paper & Pen", 80f, 65f, 40f, Color.WHITE)
    // As long as it loads.
    if (loaded < 4) box(0f, 100f, width * (loaded + 1) / 5, 8f, CLAY)
    page.tap?.let {
        ring(it.x * width, it.y * height, 34f, CLAY)
        box(it.x * width - 9f, it.y * height - 9f, 18f, 18f, CLAY, 9f)
    }
}

/** A screen with NyX on it: a terminal that goes on, and the page beside it. */
internal fun Pen.desktop(width: Float, height: Float, step: Int, page: FakePage, loaded: Int) {
    box(0f, 0f, width, height, 0xFF6F8A93.toInt())
    box(0f, 0f, width, height * 0.028f, 0xFFE9ECEC.toInt())
    words("NyX   File   Edit   View", width * 0.02f, height * 0.02f, height * 0.015f)
    within(width * 0.05f, height * 0.08f, width * 0.9f, height * 0.84f) { window(width * 0.9f, height * 0.84f, step, page, loaded) }
}

/** A window of NyX. */
internal fun Pen.window(width: Float, height: Float, step: Int, page: FakePage, loaded: Int) {
    val bar = height * 0.05f
    box(0f, 0f, width, height, 0xFFF3EFE6.toInt(), 20f)
    listOf(0xFFE0665A, 0xFFE4B04A, 0xFF63B45B).forEachIndexed { index, color ->
        box(bar * (0.4f + index * 0.6f), bar * 0.32f, bar * 0.36f, bar * 0.36f, color.toInt(), bar * 0.18f)
    }
    words("web", width / 2, bar * 0.66f, bar * 0.4f)
    box(0f, bar, width / 2, height - bar, NIGHT)
    val size = height * 0.019f
    val log = listOf("> pnpm test checkout", "  cart adds a line", "  voucher is checked", "  total is rounded", "  payment asks once", "  receipt has a number")
    repeat(8 + step % 14) { line ->
        val text = log[line % log.size]
        words(text, size, bar + size * 2 * (line + 1), size, if (text.startsWith(">")) 0xFFE9C78A.toInt() else 0xFFB9D3C6.toInt())
    }
    val scale = (width / 2) / FakePage.WIDTH
    within(width / 2, bar, FakePage.WIDTH.toFloat(), (height - bar) / scale, scale) { shop(page, loaded) }
}
