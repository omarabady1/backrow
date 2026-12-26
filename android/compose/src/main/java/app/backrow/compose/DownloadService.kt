package app.backrow.compose

import android.Manifest
import android.app.Activity
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.PowerManager
import android.util.Log
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch

/**
 * Downloads go on when the app isn't on screen. Android only lets them with a notification, which
 * shows how far they are.
 */
class DownloadService : Service() {
    private val scope = MainScope()
    private val notices by lazy { getSystemService(NotificationManager::class.java) }

    /** The phone's processor would sleep with the screen off. */
    private val awake by lazy {
        getSystemService(PowerManager::class.java)
            .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "BackRow:downloads")
            .apply { setReferenceCounted(false) }
    }
    private var follows = false
    private var lastStart = 0

    override fun onBind(intent: Intent?) = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        lastStart = startId
        if (intent?.action == PAUSE) {
            Downloads.pauseAll()
            if (!follows) stopSelf()
            return START_NOT_STICKY
        }
        makeChannels()
        // Android wants it within seconds, whatever comes after.
        val notice = progress(Downloads.now.value)
        if (Build.VERSION.SDK_INT >= 29) {
            startForeground(ON_ITS_WAY, notice, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
        } else {
            startForeground(ON_ITS_WAY, notice)
        }
        if (!follows) {
            follows = true
            scope.launch { follow() }
        }
        return START_NOT_STICKY
    }

    private suspend fun follow() {
        var before = emptySet<String>()
        Downloads.now.collect { page ->
            val finished = page.asked.filter { it.done && it.key in before }
            before = page.asked.filter { !it.done }.map { it.key }.toSet()
            if (!isShown) for (one in finished) tell(one.name, "Downloaded. It's ready to watch.", one.key)
            if (page.asked.any { it.moves }) awake.acquire(AWAKE_MS) else awake.release()
            if (page.goesOn) {
                notices.notify(ON_ITS_WAY, progress(page))
            } else {
                stopSelf(lastStart)
            }
        }
    }

    private fun progress(page: DownloadsPage): Notification {
        val all = page.asked.filter { it.goesOn }
        val first = all.find { it.moves } ?: all.firstOrNull()
        val more = if (all.size > 1) " and ${all.size - 1} more" else ""
        val pause = Intent(this, DownloadService::class.java).setAction(PAUSE)
        val pauses = PendingIntent.getService(this, 0, pause, PendingIntent.FLAG_IMMUTABLE)
        return Notification.Builder(this, PROGRESS)
            .setSmallIcon(R.drawable.download)
            .setColor(RED)
            .setContentTitle(first?.name.orEmpty() + more)
            .setContentText(first?.run { "$amount · $line" })
            .setProgress(1000, ((first?.part ?: 0f) * 1000).toInt(), first == null || first.part == 0f)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setShowWhen(false)
            .setContentIntent(opens())
            .addAction(Notification.Action.Builder(null, "Pause", pauses).build())
            .apply {
                if (Build.VERSION.SDK_INT >= 31) {
                    setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE)
                }
            }
            .build()
    }

    /** Opens the app, on the page of downloads. */
    private fun opens() = PendingIntent.getActivity(
        this,
        1,
        Intent(this, MovieActivity::class.java).setAction(SHOW),
        PendingIntent.FLAG_IMMUTABLE,
    )

    private fun tell(title: String, line: String, about: String) = notices.notify(
        about,
        NEWS,
        Notification.Builder(this, FINISHED)
            .setSmallIcon(R.drawable.download)
            .setColor(RED)
            .setContentTitle(title)
            .setContentText(line)
            .setContentIntent(opens())
            .setAutoCancel(true)
            .build(),
    )

    private fun makeChannels() = notices.createNotificationChannels(
        listOf(
            NotificationChannel(PROGRESS, "Downloads on their way", NotificationManager.IMPORTANCE_LOW),
            NotificationChannel(FINISHED, "Finished downloads", NotificationManager.IMPORTANCE_DEFAULT),
        ),
    )

    /** Android 15 and later let an app do this for six hours a day while it isn't on screen. */
    override fun onTimeout(startId: Int, fgsType: Int) {
        tell("Downloads are waiting", "Open BackRow to go on with them.", "waiting")
        stopSelf()
    }

    override fun onDestroy() {
        scope.cancel()
        awake.release()
        super.onDestroy()
    }

    companion object {
        /** The app is on screen, so nobody has to be told what's there to see. */
        var isShown = false

        /** What a notification that's pressed opens the app with. */
        const val SHOW = "app.backrow.DOWNLOADS"
        private const val PAUSE = "app.backrow.PAUSE_DOWNLOADS"
        private const val PROGRESS = "downloads"
        private const val FINISHED = "finished"
        private const val ON_ITS_WAY = 1
        private const val NEWS = 2
        private const val RED = 0xFFC81E27.toInt()

        /** Longer than it takes for the next news of a download. */
        private const val AWAKE_MS = 10 * 60_000L

        /** Only while the app is on screen: Android doesn't let it start later. */
        fun start(activity: Activity) {
            askToNotify(activity)
            try {
                activity.startForegroundService(Intent(activity, DownloadService::class.java))
            } catch (e: IllegalStateException) {
                Log.w("BackRow", "Downloads only go on while the app is open", e)
            }
        }

        /** Once. Without it downloads go on too, only unseen. */
        private fun askToNotify(activity: Activity) {
            if (Build.VERSION.SDK_INT < 33) return
            val allowed = activity.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS)
            val asked = activity.getSharedPreferences("downloads", Context.MODE_PRIVATE)
            if (allowed == PackageManager.PERMISSION_GRANTED || asked.getBoolean("asked", false)) return
            asked.edit().putBoolean("asked", true).apply()
            activity.requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 0)
        }
    }
}
