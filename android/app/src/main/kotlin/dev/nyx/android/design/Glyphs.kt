package dev.nyx.android.design

/** Every icon of the app, from the design. */
object Glyphs {
    val Back = Glyph(24f, 1.7f) { line("M15 5 l-7 7 l7 7") }
    val Plus = Glyph(24f, 1.7f) { line("M12 5 v14 M5 12 h14") }

    val Scan = Glyph(24f, 1.7f) {
        line(
            "M4 8 V5.5 A1.5 1.5 0 0 1 5.5 4 H8 M16 4 h2.5 A1.5 1.5 0 0 1 20 5.5 V8 " +
                "M20 16 v2.5 a1.5 1.5 0 0 1 -1.5 1.5 H16 M8 20 H5.5 A1.5 1.5 0 0 1 4 18.5 V16",
        )
        line("M7.5 12 h9")
    }

    val Branch = Glyph(24f, 1.7f) {
        circle(6.5f, 5.5f, 2.2f)
        circle(6.5f, 18.5f, 2.2f)
        circle(17.5f, 8f, 2.2f)
        line("M6.5 7.7 v8.6 M17.5 10.2 c0 4 -6 3 -9.5 6.5")
    }

    val Question = Glyph(24f, 2.2f) { line("M9 9.2 A3 3 0 1 1 13 12 c-0.7 0.4 -1 0.9 -1 1.8 M12 17.5 h0.01") }

    val Globe = Glyph(24f, 1.7f) {
        circle(12f, 12f, 8.5f)
        line("M3.5 12 h17 M12 3.5 c3 3 3 14 0 17 M12 3.5 c-3 3 -3 14 0 17")
    }

    val Laptop = Glyph(24f, 1.7f) {
        box(5f, 5f, 14f, 10f, 2f)
        line("M2.5 19 h19")
    }

    /** Between the phone and the Mac, once they are paired or when they cannot meet. */
    val Tick = Glyph(24f, 2.4f) { line("M5 12.5 l4.5 4.5 L19 7.5") }
    val Cross = Glyph(24f, 2.4f) { line("M6.5 6.5 l11 11 M17.5 6.5 l-11 11") }

    /** The link to the Mac or to the network is gone. */
    val Offline = Glyph(24f, 1.7f) {
        line(
            "M4 4 l16 16 M8.5 14.5 a5 5 0 0 1 6 -0.6 M5 11 a10 10 0 0 1 3 -2 M19 11 a10 10 0 0 0 -7 -2.8 M12 18.5 h0.01",
        )
    }

    /** [Question] with the thin line of the other icons, for a banner. */
    val QuestionThin = Glyph(24f, 1.7f) { line("M9 9.2 A3 3 0 1 1 13 12 c-0.7 0.4 -1 0.9 -1 1.8 M12 17.5 h0.01") }
    val Refresh = Glyph(24f, 1.7f) { line("M19 12 a7 7 0 1 1 -2 -5 M19 4 v4 h-4") }
    val Pencil = Glyph(24f, 1.7f) { line("M5 19 l1 -4 L16 5 l3 3 L9 18 z") }
    val Forward = Glyph(24f, 1.7f) { line("M9 5.5 l6.5 6.5 L9 18.5") }
    val Send = Glyph(24f, 1.7f) { line("M12 19 V5 M6 11 l6 -6 l6 6") }
    val Microphone = Glyph(24f, 1.7f) {
        box(9f, 3.5f, 6f, 11f, 3f)
        line("M5.5 11.5 a6.5 6.5 0 0 0 13 0 M12 18 v3")
    }
    val Paste = Glyph(24f, 1.7f) {
        box(5f, 5f, 14f, 15.5f, 2.5f)
        line("M9 3.5 h6 v3 H9 z")
    }

    /** The keyboard on the screen, and the way to put it away. */
    val Keyboard = Glyph(24f, 1.7f) {
        box(2.5f, 6f, 19f, 12f, 2.5f)
        line("M6.5 10 h0.01 M10.2 10 h0.01 M13.8 10 h0.01 M17.5 10 h0.01 M8 14 h8")
    }
    val KeyboardDown = Glyph(24f, 1.7f) {
        box(2.5f, 3.5f, 19f, 11.5f, 2.5f)
        line("M6.5 7.3 h0.01 M10.2 7.3 h0.01 M13.8 7.3 h0.01 M17.5 7.3 h0.01 M8 11.2 h8 M9 18.5 l3 3 l3 -3")
    }
    val Split = Glyph(24f, 1.7f) {
        box(3.5f, 5f, 17f, 14f, 3f)
        line("M12 5 v14")
    }

    /** All of the width between two edges. */
    val FitWidth = Glyph(24f, 1.7f) { line("M4 5 v14 M20 5 v14 M7.5 12 h9 M10 9.5 L7.5 12 l2.5 2.5 M14 9.5 l2.5 2.5 l-2.5 2.5") }
    /** Several that work side by side, one behind the other. */
    val Agents = Glyph(24f, 1.7f) {
        circle(8.2f, 12f, 4.7f)
        line("M12.6 7.6 a4.7 4.7 0 0 1 0 8.8 M17 7.6 a4.7 4.7 0 0 1 0 8.8")
    }
    val More = Glyph(24f, 1.7f) {
        circle(12f, 5.5f, 0.9f)
        circle(12f, 12f, 0.9f)
        circle(12f, 18.5f, 0.9f)
    }

    /** [Tick] and [Cross] with the thin line of the other icons, for a button or a row. */
    val Yes = Glyph(24f, 1.7f) { line("M5 12.5 l4.5 4.5 L19 7.5") }
    val No = Glyph(24f, 1.7f) { line("M6.5 6.5 l11 11 M17.5 6.5 l-11 11") }

    /** Before a line that says what went wrong. */
    val CrossSmall = Glyph(24f, 2.2f) { line("M6.5 6.5 l11 11 M17.5 6.5 l-11 11") }

    // Not all of these are in the design: it has no search, no "other" step and no way back to the newest line.
    /** [Tick] and [CrossSmall] at the size of a line of text. */
    val Done = Glyph(24f, 2.2f) { line("M5 12.5 l4.5 4.5 L19 7.5") }
    val Moon = Glyph(24f, 1.7f) { line("M19.5 14 A8 8 0 1 1 9.5 4.5 A6.5 6.5 0 0 0 19.5 14 z") }
    val Waves = Glyph(24f, 1.7f) { line("M3.5 9.5 c2.8 -3 5.7 -3 8.5 0 c2.8 3 5.7 3 8.5 0 M3.5 15.5 c2.8 -3 5.7 -3 8.5 0 c2.8 3 5.7 3 8.5 0") }
    val Letters = Glyph(24f, 1.7f) { line("M4 18 L9 6 l5 12 M5.7 14 h6.6 M15.5 18 l2.7 -7 l2.8 7 M16.5 15.5 h3.5") }
    val Prompt = Glyph(24f, 1.7f) { line("M5 7 l5 5 l-5 5 M12.5 18 H19") }
    val Bell = Glyph(24f, 1.7f) { line("M6 16.5 V11 a6 6 0 0 1 12 0 v5.5 l1.5 1.5 h-15 z M10 20.5 h4") }
    val Copy = Glyph(24f, 1.7f) {
        box(8.5f, 8.5f, 11f, 11f, 2.5f)
        line("M15.5 5.5 H6 A1.5 1.5 0 0 0 4.5 7 v9")
    }
    val SplitDown = Glyph(24f, 1.7f) {
        box(3.5f, 5f, 17f, 14f, 3f)
        line("M3.5 12 h17")
    }
    val ToBottom = Glyph(24f, 1.7f) { line("M12 5 v13 M6 12.5 l6 6 l6 -6") }
    val Picture = Glyph(24f, 1.7f) {
        box(3.5f, 5f, 17f, 14f, 3f)
        circle(8.5f, 9.8f, 1.5f)
        line("M4 17 l5 -4 l3 2.5 l4 -4.5 l4.5 4.5")
    }
    /** A sheet of paper with a folded corner, and the same with something written on it. */
    val File = Glyph(24f, 1.7f) { line(SHEET) }
    val TextFile = Glyph(24f, 1.7f) { line("$SHEET M8.8 12.5 h6.4 M8.8 16 h6.4") }
    val Archive = Glyph(24f, 1.7f) {
        box(3.5f, 5f, 17f, 4.5f, 1.2f)
        line("M5 9.5 V19 h14 V9.5 M10 13 h4")
    }
    val Film = Glyph(24f, 1.7f) {
        box(3.5f, 5.5f, 17f, 13f, 2.5f)
        line("M10.3 9 l4.7 3 l-4.7 3 z")
    }
    val Camera = Glyph(24f, 1.7f) {
        line("M4 8.5 h3.5 L9 5.5 h6 l1.5 3 H20 V18.5 H4 z")
        circle(12f, 13.2f, 3.2f)
    }
    val Select = Glyph(24f, 1.7f) { line("M12 5 v14 M8.5 3.5 c2 0 3.5 0.5 3.5 2 c0 -1.5 1.5 -2 3.5 -2 M8.5 20.5 c2 0 3.5 -0.5 3.5 -2 c0 1.5 1.5 2 3.5 2") }
    val Folder = Glyph(24f, 1.7f) { line("M3.5 6.5 h6 l2 2.5 h9 v9.5 h-17 z") }
    val Down = Glyph(24f, 1.7f) { line("M5.5 9 l6.5 6.5 L18.5 9") }

    /** As bare as [Plus], which it stands beside. */
    val Slash = Glyph(24f, 1.7f) { line("M14.8 5 l-5.6 14") }
    val Stop = Glyph(24f, 1.7f) { box(7f, 7f, 10f, 10f, 2f) }
    val Undo = Glyph(24f, 1.7f) { line("M8.5 5 L4.5 9 l4 4 M5 9 h9.5 a5 5 0 0 1 0 10 H9") }
    val Minus = Glyph(24f, 1.7f) { line("M5 12 h14") }
    val Repair = Glyph(24f, 1.7f) {
        line(
            "M14.5 6.5 a4 4 0 0 1 5 -1 l-2.6 2.6 l1.5 1.5 L21 7 a4 4 0 0 1 -5.5 5 L8 19.5 a2 2 0 0 1 -3 -3 " +
                "L12.5 9 a4 4 0 0 1 2 -2.5 z",
        )
    }
    val Chat = Glyph(24f, 1.7f) { line("M4 5.5 h16 v11 h-9 L6.5 20 v-3.5 H4 z") }
    val Read = Glyph(24f, 1.7f) {
        line("M2.5 12 S6 5.5 12 5.5 S21.5 12 21.5 12 S18 18.5 12 18.5 S2.5 12 2.5 12 z")
        circle(12f, 12f, 2.8f)
    }

    /** Through the pages of a browser. The arrow without a shaft leads out of a screen. */
    val PageBack = Glyph(24f, 1.7f) { line("M19 12 H5 M11 6 l-6 6 l6 6") }
    val PageForward = Glyph(24f, 1.7f) { line("M5 12 h14 M13 6 l6 6 l-6 6") }
    val Share = Glyph(24f, 1.7f) { line("M12 15 V4 M8 7.5 L12 3.5 l4 4 M7 11 H5 v9 h14 v-9 h-2") }
    val Save = Glyph(24f, 1.7f) { line("M12 4 v11 M7.5 11 l4.5 4.5 L16.5 11 M5 19.5 h14") }
    val Clock = Glyph(24f, 1.7f) {
        circle(12f, 12f, 8f)
        line("M12 7.5 V12 l3 2")
    }

    /** A dial with its needle: how much is used. */
    val Gauge = Glyph(24f, 1.7f) { line("M4.5 17.5 a8.5 8.5 0 1 1 15 0 M12 13.5 l3.8 -4.2") }
    val Calendar = Glyph(24f, 1.7f) {
        box(4f, 5.5f, 16f, 14f, 2.5f)
        line("M4 10 h16 M8.5 3.5 v3.5 M15.5 3.5 v3.5")
    }
    val Info = Glyph(24f, 1.7f) {
        circle(12f, 12f, 8f)
        line("M12 11.3 v4.7 M12 8 h0.01")
    }

    /** A lamp: what an agent thought. */
    val Thought = Glyph(24f, 1.7f) { line("M9.3 15.8 C9.3 14 6.5 13 6.5 9.5 a5.5 5.5 0 0 1 11 0 C17.5 13 14.7 14 14.7 15.8 z M9.8 18.6 h4.4 M11 21 h2") }
    val Search = Glyph(24f, 1.7f) {
        circle(10.5f, 10.5f, 6f)
        line("M15 15 l5 5")
    }
    val Other = Glyph(24f, 1.7f) { line("M6 12 h0.01 M12 12 h0.01 M18 12 h0.01") }
    val Risk = Glyph(24f, 1.7f) { line("M12 4 L21 19.5 H3 z M12 10 v4.5 M12 17 h0.01") }

    // The destinations.
    val Workspace = Glyph(24f, 1.7f) {
        box(3.5f, 5f, 17f, 14f, 3f)
        line("M12 5 v14 M12 12 h8.5")
    }
    val Changes = Glyph(24f, 1.7f) { line("M12 4 v9 M7.5 8.5 h9 M7.5 18.5 h9") }
    val Findings = Glyph(24f, 1.7f) { line("M6 21 V4.5 h12 l-2.5 4 l2.5 4 H6") }
    val Settings = Glyph(24f, 1.7f) {
        circle(12f, 12f, 3f)
        line(
            "M12 3.5 v3 M12 17.5 v3 M3.5 12 h3 M17.5 12 h3 M6 6 l2.1 2.1 M15.9 15.9 L18 18 " +
                "M18 6 l-2.1 2.1 M8.1 15.9 L6 18",
        )
    }

    // The states of a pane.
    val Waiting = Glyph(20f, 1.9f) {
        circle(10f, 10f, 9f, filled = true)
        line("M7.7 8 a2.4 2.4 0 1 1 3.5 2.1 c-0.8 0.5 -1.2 0.9 -1.2 1.7 M10 14.3 h0.01", onTop = true)
    }
    val Working = Glyph(20f, 1.9f) {
        circle(4f, 10f, 2f, filled = true)
        circle(10f, 10f, 2f, filled = true)
        circle(16f, 10f, 2f, filled = true)
    }
    val Running = Glyph(20f, 1.9f) {
        line("M10 3 a7 7 0 1 0 7 7")
        line("M8.5 7.5 l3.5 2.5 l-3.5 2.5")
    }
    val Idle = Glyph(20f, 1.9f) { circle(10f, 10f, 5.5f) }
    val Finished = Glyph(20f, 1.9f) {
        circle(10f, 10f, 7.5f)
        line("M6.8 10.2 l2.2 2.2 l4.2 -4.6")
    }

    /** Not in the design, which has no failed pane: drawn as the counterpart of [Finished]. */
    val Failed = Glyph(20f, 1.9f) {
        circle(10f, 10f, 7.5f)
        line("M7.6 7.6 l4.8 4.8 M12.4 7.6 l-4.8 4.8")
    }
}

private const val SHEET = "M13.5 3.5 H7.5 A2 2 0 0 0 5.5 5.5 V18.5 A2 2 0 0 0 7.5 20.5 H16.5 A2 2 0 0 0 18.5 18.5 V8.5 z M13.5 3.5 V8.5 H18.5"
