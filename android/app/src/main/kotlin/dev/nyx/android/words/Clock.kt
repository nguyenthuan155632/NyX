package dev.nyx.android.words

import android.text.format.DateFormat
import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.LocalContext
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.Locale

/** The time of day of [unix] seconds: "14:32", or "2:32 PM" where that is the custom. */
fun clockTime(unix: Long, zone: ZoneId, hours24: Boolean): String =
    DateTimeFormatter.ofPattern(if (hours24) "HH:mm" else "h:mm a", Locale.US)
        .format(Instant.ofEpochSecond(unix).atZone(zone))

/** Whether the person has the phone write 14:32 rather than 2:32 PM. */
@Composable
fun hours24(): Boolean = DateFormat.is24HourFormat(LocalContext.current)
