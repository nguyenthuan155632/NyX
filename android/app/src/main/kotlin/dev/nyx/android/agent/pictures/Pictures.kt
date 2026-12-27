package dev.nyx.android.agent.pictures

import android.graphics.BitmapFactory
import android.util.LruCache
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.Loaded
import dev.nyx.android.link.PictureData
import dev.nyx.android.link.PictureRef
import dev.nyx.android.link.pictures
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit
import kotlinx.coroutines.withContext

/** A picture and the item of the conversation it is in. */
data class Shot(val item: String, val ref: PictureRef) {
    val key: String get() = "$item ${ref.id}"

    /** Width to height. A size that is not known yet counts as that of a laptop. */
    val aspect: Float
        get() {
            val width = ref.width ?: 0
            val height = ref.height ?: 0
            return if (width > 0 && height > 0) width.toFloat() / height else 1.5f
        }
}

/** Every picture of the conversation, in its order. */
fun shotsOf(items: List<AgentItem>): List<Shot> = items.flatMap { item -> item.pictures.map { Shot(item.id, it) } }

/** Where the pictures come from, ready to be drawn. */
interface Pictures {
    /** What is at hand of [shot], in any size. */
    fun kept(shot: Shot): ImageBitmap?

    /** [side] is the longest side it is shown with, in pixels. */
    suspend fun load(shot: Shot, side: Int): Loaded<ImageBitmap>
}

object NoPictures : Pictures {
    override fun kept(shot: Shot): ImageBitmap? = null
    override suspend fun load(shot: Shot, side: Int): Loaded<ImageBitmap> = Loaded.Loading
}

/** Reads pictures from the Mac, decodes them beside the main thread and keeps the last ones. */
class PictureStore(
    private val work: CoroutineDispatcher = Dispatchers.Default,
    private val read: suspend (item: String, picture: String, maxSide: Int) -> Loaded<PictureData>,
) : Pictures {
    private data class Key(val shot: String, val side: Int)

    private val memory = object : LruCache<Key, ImageBitmap>(MEMORY) {
        override fun sizeOf(key: Key, value: ImageBitmap) = value.width * value.height * 4
    }

    /** The Mac does four things at a time that take long, and others wait for theirs. */
    private val turns = Semaphore(3)

    override fun kept(shot: Shot): ImageBitmap? = Sides.reversed().firstNotNullOfOrNull { memory[Key(shot.key, it)] }

    override suspend fun load(shot: Shot, side: Int): Loaded<ImageBitmap> {
        val key = Key(shot.key, sideFor(side))
        memory[key]?.let { return Loaded.Ready(it) }
        val answer = turns.withPermit {
            withContext(work) {
                when (val data = read(shot.item, shot.ref.id, key.side)) {
                    is Loaded.Ready -> decode(data.value.bytes, key.side)?.let { Loaded.Ready(it) } ?: Loaded.Failed("")
                    is Loaded.Failed -> data
                    Loaded.Loading -> Loaded.Loading
                }
            }
        }
        if (answer is Loaded.Ready) memory.put(key, answer.value)
        return answer
    }

    private companion object {
        const val MEMORY = 48 * 1024 * 1024
    }
}

/** The sizes that are asked for, so that places of nearly the same size share a picture. */
private val Sides = listOf(512, 1024, 2560)

internal fun sideFor(side: Int): Int = Sides.find { it >= side } ?: Sides.last()

internal fun decode(bytes: ByteArray, side: Int): ImageBitmap? {
    val options = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)
    options.inSampleSize = sampleFor(options.outWidth, options.outHeight, side)
    options.inJustDecodeBounds = false
    return BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)?.asImageBitmap()
}

/** By how much to divide a picture while it is decoded: a power of two that leaves at least [side] pixels. */
internal fun sampleFor(width: Int, height: Int, side: Int): Int {
    var sample = 1
    while (maxOf(width, height) / (sample * 2) >= side) sample *= 2
    return sample
}
