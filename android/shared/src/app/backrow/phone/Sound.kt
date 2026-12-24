package app.backrow.phone

import android.app.Activity
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.MediaMetadata
import android.media.session.MediaSession
import android.media.session.PlaybackState
import android.os.SystemClock

/**
 * The movie's sound among the phone's others. Music stops for it, and it stops for a call, for
 * another app's sound and for headphones that are pulled out. Headphones' own buttons work on it.
 */
internal class Sound(private val activity: Activity) {
    private val audio by lazy { activity.getSystemService(AudioManager::class.java) }
    private var session: MediaSession? = null
    private var hasFocus = false

    private val focus by lazy {
        val movie = AudioAttributes.Builder()
            .setUsage(AudioAttributes.USAGE_MEDIA)
            .setContentType(AudioAttributes.CONTENT_TYPE_MOVIE)
            .build()
        AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
            .setAudioAttributes(movie)
            .setOnAudioFocusChangeListener { change ->
                // For a sound that's soon over, Android only turns the movie down.
                if (change == AudioManager.AUDIOFOCUS_LOSS || change == AudioManager.AUDIOFOCUS_LOSS_TRANSIENT) {
                    hasFocus = false
                    say("pause")
                }
            }
            .build()
    }

    private val unplugged = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) = say("pause")
    }

    private fun say(what: String) = Native.send("movie", """{"do":"$what"}""")

    /** What's open and whether it plays, or nothing. */
    fun follow(title: String?, playing: Boolean) {
        if (title == null) return end()
        val now = session ?: begin()
        now.setMetadata(
            MediaMetadata.Builder().putString(MediaMetadata.METADATA_KEY_TITLE, title).build(),
        )
        val state = if (playing) PlaybackState.STATE_PLAYING else PlaybackState.STATE_PAUSED
        now.setPlaybackState(
            PlaybackState.Builder()
                .setActions(BUTTONS)
                .setState(
                    state,
                    PlaybackState.PLAYBACK_POSITION_UNKNOWN,
                    if (playing) 1f else 0f,
                    SystemClock.elapsedRealtime(),
                )
                .build(),
        )
        if (playing && !hasFocus) {
            hasFocus = audio.requestAudioFocus(focus) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED
        }
    }

    private fun begin(): MediaSession {
        activity.volumeControlStream = AudioManager.STREAM_MUSIC
        activity.registerReceiver(unplugged, IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY))
        return MediaSession(activity, "BackRow").also {
            it.setCallback(Buttons())
            it.isActive = true
            session = it
        }
    }

    fun end() {
        val open = session ?: return
        session = null
        open.release()
        activity.unregisterReceiver(unplugged)
        audio.abandonAudioFocusRequest(focus)
        hasFocus = false
    }

    private inner class Buttons : MediaSession.Callback() {
        override fun onPlay() = say("play")
        override fun onPause() = say("pause")
        override fun onStop() = say("pause")
        override fun onSkipToNext() = say("after")
        override fun onSkipToPrevious() = say("before")
        override fun onFastForward() = Native.send("movie", """{"do":"jump","by":10}""")
        override fun onRewind() = Native.send("movie", """{"do":"jump","by":-10}""")
    }

    private companion object {
        const val BUTTONS = PlaybackState.ACTION_PLAY or PlaybackState.ACTION_PAUSE or
            PlaybackState.ACTION_PLAY_PAUSE or PlaybackState.ACTION_STOP or
            PlaybackState.ACTION_SKIP_TO_NEXT or PlaybackState.ACTION_SKIP_TO_PREVIOUS or
            PlaybackState.ACTION_FAST_FORWARD or PlaybackState.ACTION_REWIND
    }
}
