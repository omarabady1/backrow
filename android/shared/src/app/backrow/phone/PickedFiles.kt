package app.backrow.phone

import android.content.ContentResolver
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.OpenableColumns
import java.io.IOException

/** The files a person picked, which only Android can open. */
class PickedFiles(context: Context) {
    private val resolver: ContentResolver = context.contentResolver

    /** Keeps the leave to open it, so that the movie can go on another day. */
    fun keep(uri: Uri) {
        try {
            resolver.takePersistableUriPermission(uri, Intent.FLAG_GRANT_READ_URI_PERMISSION)
        } catch (_: SecurityException) {
            // Not every app that has files gives it for longer than now.
        }
    }

    fun open(address: String): Int? = try {
        resolver.openFileDescriptor(Uri.parse(address), "r")?.detachFd()
    } catch (_: IOException) {
        null
    } catch (_: SecurityException) {
        null
    }

    fun name(address: String): String? = try {
        val name = arrayOf(OpenableColumns.DISPLAY_NAME)
        resolver.query(Uri.parse(address), name, null, null, null)?.use {
            if (it.moveToFirst()) it.getString(0) else null
        }
    } catch (_: SecurityException) {
        null
    }
}
