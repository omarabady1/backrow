package app.backrow.compose

import android.graphics.BitmapFactory
import android.util.LruCache
import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import app.backrow.phone.Native
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.withContext

/** Pictures of addons, decoded no larger than they're shown. The Rust part keeps the files. */
private object Pictures {
    private const val KEEP_KB = 64 * 1024

    private val kept = object : LruCache<String, ImageBitmap>(KEEP_KB) {
        override fun sizeOf(key: String, value: ImageBitmap) = value.width * value.height * 4 / 1024
    }

    /** Each waits for its server, but a phone's connection isn't for dozens at a time. */
    @OptIn(ExperimentalCoroutinesApi::class)
    private val few = Dispatchers.IO.limitedParallelism(8)

    /** What there is of it already, in the size that fits best. */
    fun known(address: String, wide: Int): ImageBitmap? =
        (Sizes.filter { it >= wide } + Sizes.filter { it < wide }.reversed())
            .firstNotNullOfOrNull { kept.get("$it $address") }

    suspend fun get(address: String, wide: Int): ImageBitmap? = kept.get("$wide $address")
        ?: withContext(few) {
            Native.picture(address)?.let { decode(it, wide) }?.also { kept.put("$wide $address", it) }
        }

    private fun decode(file: ByteArray, wide: Int): ImageBitmap? {
        val about = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(file, 0, file.size, about)
        var smaller = 1
        while (about.outWidth / (smaller * 2) >= wide) smaller *= 2
        val how = BitmapFactory.Options().apply { inSampleSize = smaller }
        return BitmapFactory.decodeByteArray(file, 0, file.size, how)?.asImageBitmap()
    }
}

private val Sizes = listOf(128, 256, 512, 1024, 2048)

/** An addon's picture filling its place, and what's [behind] until it's there, or if it never is. */
@Composable
fun Picture(
    address: String?,
    modifier: Modifier = Modifier,
    align: Alignment = Alignment.Center,
    fill: Color = Ink.waiting,
    scale: ContentScale = ContentScale.Crop,
    /** For when there's no picture at the first address. */
    or: String? = null,
    behind: @Composable () -> Unit = {},
) = BoxWithConstraints(modifier.background(fill), contentAlignment = Alignment.Center) {
    // One of a few sizes, so that a picture that's growing isn't decoded again and again.
    val wide = Sizes.find { it >= constraints.maxWidth } ?: Sizes.last()
    val known = remember(address) { address?.let { Pictures.known(it, wide) } }
    val picture by produceState(known, address, or, wide) {
        value = listOfNotNull(address, or).firstNotNullOfOrNull { Pictures.get(it, wide) }
    }
    // One that was waited for comes in softly.
    val strength = remember { Animatable(if (known != null) 1f else 0f) }
    LaunchedEffect(picture != null) { if (picture != null) strength.animateTo(1f, settles(TRAVELS)) }
    if (strength.value < 1f) Box(contentAlignment = Alignment.Center) { behind() }
    val shown = picture ?: return@BoxWithConstraints
    Image(
        shown,
        contentDescription = null,
        Modifier.fillMaxSize(),
        alignment = align,
        contentScale = scale,
        alpha = strength.value,
    )
}
