package app.backrow.phone

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.DocumentsContract
import android.provider.Settings
import java.io.File
import java.io.IOException
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import org.json.JSONObject

/**
 * The folder that movies download into. Android lets an app save in Downloads by itself. For most
 * other places the person has to allow it in the phone's settings, and only then they're asked.
 */
class MovieFolder(private val activity: Activity) {
    private val asks = MutableStateFlow(false)

    /** Whether the folder that was chosen needs the person's permission. */
    val needsPermission: StateFlow<Boolean> = asks.asStateFlow()

    /** What was chosen, until it's in use. */
    private var chosen: File? = null
    private var asked = false

    /** Before Android 11 even Downloads needs permission, so that's asked at the start. */
    fun start() {
        if (Build.VERSION.SDK_INT >= 30 || allowed(activity)) return
        val saved = activity.getPreferences(Context.MODE_PRIVATE)
        if (saved.getBoolean(ASKED, false)) return
        saved.edit().putBoolean(ASKED, true).apply()
        chosen = downloads()
        allow()
    }

    fun pick() {
        val pick = Intent(Intent.ACTION_OPEN_DOCUMENT_TREE).putExtra(Intent.EXTRA_LOCAL_ONLY, true)
        if (Build.VERSION.SDK_INT >= 26) {
            val first = DocumentsContract.buildDocumentUri(STORAGE, "primary:${Environment.DIRECTORY_MOVIES}")
            pick.putExtra(DocumentsContract.EXTRA_INITIAL_URI, first)
        }
        @Suppress("DEPRECATION")
        activity.startActivityForResult(pick, PICK)
    }

    /** Whether the result was this one's. */
    fun onResult(request: Int, result: Int, data: Intent?): Boolean {
        if (request != PICK) return false
        val uri = data?.data
        if (result != Activity.RESULT_OK || uri == null) return true
        val folder = path(uri)
        when {
            folder == null -> use(null)
            takesFiles(folder) || allowed(activity) -> use(folder)
            else -> {
                chosen = folder
                asks.value = true
            }
        }
        return true
    }

    /** Opens the phone's own question. */
    fun allow() {
        asks.value = false
        asked = true
        if (Build.VERSION.SDK_INT >= 30) {
            val app = Uri.fromParts("package", activity.packageName, null)
            activity.startActivity(Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION, app))
        } else {
            activity.requestPermissions(arrayOf(Manifest.permission.WRITE_EXTERNAL_STORAGE), ALLOW)
        }
    }

    fun forget() {
        asks.value = false
        chosen = null
    }

    /** The app is in front again, maybe after that question. */
    fun shown() {
        val folder = chosen?.takeIf { asked } ?: return
        asked = false
        chosen = null
        // What was there before stays when it wasn't allowed.
        if (allowed(activity)) use(folder)
    }

    /** Back to Downloads. */
    fun reset() = Native.send("settings", """{"do":"usualFolder"}""")

    /** The Rust part tries it, and says when it can't save there. */
    private fun use(folder: File?) {
        val path = folder?.path ?: JSONObject.NULL
        Native.send("settings", JSONObject().put("do", "folder").put("path", path).toString())
    }

    companion object {
        private const val PICK = 72
        private const val ALLOW = 73
        private const val ASKED = "asked for the storage"
        private const val STORAGE = "com.android.externalstorage.documents"
        private const val DOWNLOADS = "com.android.providers.downloads.documents"

        /** Where movies go until the person picks a place. */
        fun usual(app: Context): File =
            if (Build.VERSION.SDK_INT >= 30 || allowed(app)) downloads() else own(app)

        private fun own(app: Context) = app.getExternalFilesDir(null) ?: app.filesDir

        private fun downloads() = File(
            @Suppress("DEPRECATION")
            Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS),
            "BackRow",
        )

        private fun allowed(app: Context) = if (Build.VERSION.SDK_INT >= 30) {
            Environment.isExternalStorageManager()
        } else {
            val answer = app.checkSelfPermission(Manifest.permission.WRITE_EXTERNAL_STORAGE)
            answer == PackageManager.PERMISSION_GRANTED
        }

        /** Android takes only some kinds of files in some folders, and a torrent can have any. */
        private fun takesFiles(folder: File): Boolean {
            val trial = File(folder, "backrow-${System.currentTimeMillis()}.part")
            return try {
                trial.createNewFile() && trial.delete()
            } catch (_: IOException) {
                false
            }
        }

        /** The folder's path. Nothing for one that isn't on the phone or a card in it. */
        private fun path(tree: Uri): File? {
            val id = DocumentsContract.getTreeDocumentId(tree)
            val rest = id.substringAfter(':', "")
            @Suppress("DEPRECATION")
            val phone = Environment.getExternalStorageDirectory()
            return when (tree.authority) {
                STORAGE -> when (val volume = id.substringBefore(':')) {
                    "primary" -> File(phone, rest)
                    "home" -> File(File(phone, Environment.DIRECTORY_DOCUMENTS), rest)
                    else -> File("/storage/$volume", rest)
                }
                DOWNLOADS -> when {
                    id == "downloads" -> File(phone, Environment.DIRECTORY_DOWNLOADS)
                    id.startsWith("raw:") -> File(rest)
                    else -> null
                }
                else -> null
            }
        }
    }
}
