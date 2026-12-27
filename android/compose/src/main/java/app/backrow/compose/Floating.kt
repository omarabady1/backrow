package app.backrow.compose

import android.app.Activity
import android.app.PendingIntent
import android.app.PictureInPictureParams
import android.app.RemoteAction
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Rect
import android.graphics.drawable.Icon as Face
import android.os.Build
import android.util.Log
import android.util.Rational
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.BiasAlignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow

/** Android takes no small window that's wider or taller than this. */
private val SHAPES = 0.42..2.38

/** As most movies are, until it's known. */
private const val USUAL_SHAPE = 16.0 / 9

/** Clear of the buttons Android draws at the corners, in the middle and at the bottom. */
private val ABOVE = BiasAlignment(0f, -0.5f)

/** What the small window has to know of the movie. */
private data class Scene(
    /** It plays, or this person has pressed play and it waits for the others. */
    val goesOn: Boolean = false,
    val playing: Boolean = false,
    val shape: Double = USUAL_SHAPE,
    /** The app's own window, while it's the whole one. */
    val screen: IntSize = IntSize.Zero,
)

/**
 * Leaving the app while the movie plays keeps it in a small window over other apps, so that nobody
 * else's stops. Closing that window or locking the phone stops the movie for everyone, as leaving
 * does on a phone without such windows, or where the person turned them off for BackRow.
 */
class Floating(private val activity: Activity) {
    private val can by lazy {
        activity.packageManager.hasSystemFeature(PackageManager.FEATURE_PICTURE_IN_PICTURE)
    }
    private var scene = Scene()

    /** Choosing a file covers the app too, and the person comes right back. */
    var isPicking = false
        set(value) {
            field = value
            tell()
        }

    /** Keeps Android told of what plays. */
    @Composable
    fun Follow(movie: Movie, room: Room?) {
        val floats by now.collectAsState()
        val screen = LocalWindowInfo.current.containerSize
        val goesOn = movie.loaded && (movie.playing || room?.me?.ready == true)
        LaunchedEffect(goesOn, movie.playing, movie.shape, screen, floats) {
            scene = Scene(
                goesOn,
                movie.playing,
                movie.shape ?: USUAL_SHAPE,
                if (floats) scene.screen else screen,
            )
            tell()
        }
    }

    private fun tell() {
        if (can) trying { activity.setPictureInPictureParams(params()) }
    }

    /** The person goes somewhere else. */
    fun leaving() {
        if (!can || !scene.goesOn || isPicking) return
        // Since Android 12 it does this by itself, and in step with the gesture.
        if (Build.VERSION.SDK_INT < 31) {
            val floats = trying { activity.enterPictureInPictureMode(params()) }
            if (floats != true) return
        }
        // The controls are gone before the window gets small.
        changed(true)
    }

    fun changed(floats: Boolean) {
        state.value = floats
    }

    /** Some phones refuse what others take. Then leaving stops the movie. */
    private fun <T> trying(ask: () -> T): T? = try {
        ask()
    } catch (e: IllegalStateException) {
        Log.w("BackRow", "No small window", e)
        null
    } catch (e: IllegalArgumentException) {
        Log.w("BackRow", "No small window like that", e)
        null
    }

    private fun params(): PictureInPictureParams {
        val shape = scene.shape.coerceIn(SHAPES)
        val params = PictureInPictureParams.Builder()
            .setAspectRatio(Rational((shape * 1000).toInt(), 1000))
            .setSourceRectHint(picture(shape))
            .setActions(listOf(button()))
        if (Build.VERSION.SDK_INT >= 31) params.setAutoEnterEnabled(scene.goesOn && !isPicking)
        return params.build()
    }

    /** Where the picture is in the whole window, for the small one to grow out of. */
    private fun picture(shape: Double): Rect? {
        val (wide, tall) = scene.screen
        if (wide == 0 || tall == 0) return null
        val across = minOf(wide, (tall * shape).toInt())
        val down = minOf(tall, (wide / shape).toInt())
        val (left, top) = (wide - across) / 2 to (tall - down) / 2
        return Rect(left, top, left + across, top + down)
    }

    /** The one button, which is the big one of the whole window. */
    private fun button(): RemoteAction {
        val (face, label) = when {
            scene.playing -> R.drawable.pause to "Pause"
            scene.goesOn -> R.drawable.check to "You're ready. Waiting for the others"
            else -> R.drawable.play to "Play"
        }
        val press = Intent(activity, FloatingButton::class.java)
            .setAction(if (scene.goesOn) FloatingButton.PAUSE else FloatingButton.PLAY)
        val pressed = PendingIntent.getBroadcast(activity, 0, press, PendingIntent.FLAG_IMMUTABLE)
        return RemoteAction(Face.createWithResource(activity, face), label, label, pressed)
    }

    companion object {
        private val state = MutableStateFlow(false)

        /** The app is in the small window, where there's only room for the movie. */
        val now: StateFlow<Boolean> = state
    }
}

/** Hears the small window's button, which Android draws. */
class FloatingButton : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        // One from before the app was closed has nothing to play.
        if (Floating.now.value) Movies.play(intent.action == PLAY)
    }

    companion object {
        const val PLAY = "app.backrow.PLAY"
        const val PAUSE = "app.backrow.PAUSE"
    }
}

/** What's over the movie in the small window: why it doesn't play, when it doesn't. */
@Composable
fun FloatingWords(movie: Movie, party: PartyNow) {
    val download by Movies.download.collectAsState()
    // There are no controls for them to make room for.
    LaunchedEffect(Unit) { Subtitles.lift(0f) }
    // The next episode starts by itself here too, or waits for a source to be chosen.
    val offer by Skips.now.collectAsState()
    val sources by Sources.now.collectAsState()
    val next = (offer as? Offer.Next)?.seconds
    val room = party.room
    val line = when {
        party.closed != null -> "The party is over"
        !movie.isOpen -> if (room != null) "Waiting for the next movie" else "The movie is closed"
        movie.failed -> "This can't be played."
        !movie.loaded -> movie.finding ?: "Opening…"
        sources != null -> sources?.button
        room?.waits != null -> room.waits.title
        room?.me?.ready == true -> "Waiting for the others"
        next != null -> "Next episode in $next"
        !movie.playing -> room?.deed?.takeIf { room.hasCompany && it.lasts }?.line
        !movie.buffering -> null
        download?.waitsForWifi != null -> "Waiting for Wi-Fi"
        else -> "Loading…"
    }
    val dark = if (movie.loaded) Color.Transparent else Color.Black
    Box(Modifier.fillMaxSize().background(dark), ABOVE) {
        if (line == null) return@Box
        Words(
            line,
            13,
            Ink.text,
            600,
            Modifier
                .padding(8.dp)
                .clip(Corner)
                .background(Ink.page.copy(alpha = 0.88f))
                .padding(10.dp, 5.dp),
            most = 2,
            align = TextAlign.Center,
        )
    }
}
