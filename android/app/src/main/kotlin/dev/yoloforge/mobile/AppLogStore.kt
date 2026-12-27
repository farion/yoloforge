package dev.yoloforge.mobile

import android.content.ContentValues
import android.content.Context
import android.database.sqlite.SQLiteDatabase
import android.database.sqlite.SQLiteOpenHelper

/** Private, bounded diagnostics. Access only from the process log queue, never the UI thread. */
internal class AppLogStore(context: Context) :
    SQLiteOpenHelper(context.applicationContext, "app-logs.db", null, 1) {
    override fun onCreate(db: SQLiteDatabase) {
        db.execSQL("CREATE TABLE app_log (id INTEGER PRIMARY KEY AUTOINCREMENT, time INTEGER NOT NULL, message TEXT NOT NULL)")
    }

    override fun onUpgrade(db: SQLiteDatabase, oldVersion: Int, newVersion: Int) = Unit

    fun append(entry: ComponentLog.Entry) {
        val db = writableDatabase
        db.beginTransaction()
        try {
            val values = ContentValues().apply {
                put("time", entry.time)
                put("message", entry.message)
            }
            db.insertOrThrow("app_log", null, values)
            db.execSQL("DELETE FROM app_log WHERE id <= (SELECT id FROM app_log ORDER BY id DESC LIMIT 1 OFFSET ${ComponentLog.LOCAL_LIMIT})")
            db.setTransactionSuccessful()
        } finally {
            db.endTransaction()
        }
    }

    fun load(): List<ComponentLog.Entry> {
        val rows = ArrayList<ComponentLog.Entry>()
        readableDatabase.rawQuery("SELECT time, message FROM app_log ORDER BY id ASC", null).use { cursor ->
            while (cursor.moveToNext()) {
                rows.add(ComponentLog.Entry(cursor.getLong(0), ComponentLog.GUI,
                    cursor.getString(1), rows.size.toLong() - ComponentLog.LOCAL_LIMIT, "log.message"))
            }
        }
        return rows
    }
}
