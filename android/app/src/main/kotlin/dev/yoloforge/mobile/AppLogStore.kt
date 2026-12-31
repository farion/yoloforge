package dev.yoloforge.mobile

import android.content.ContentValues
import android.content.Context
import android.database.sqlite.SQLiteDatabase
import android.database.sqlite.SQLiteOpenHelper
import androidx.core.database.sqlite.transaction

/**
 * Private, bounded diagnostics. The crash handler can also append synchronously before process
 * death.
 */
internal class AppLogStore(context: Context) :
    SQLiteOpenHelper(context.applicationContext, "app-logs.db", null, 2) {
    override fun onCreate(db: SQLiteDatabase) {
        db.execSQL(
            "CREATE TABLE app_log (id INTEGER PRIMARY KEY AUTOINCREMENT, time INTEGER NOT NULL, message TEXT NOT NULL)"
        )
        createImportCheckpoint(db)
    }

    override fun onUpgrade(db: SQLiteDatabase, oldVersion: Int, newVersion: Int) {
        if (oldVersion < 2) createImportCheckpoint(db)
    }

    private fun createImportCheckpoint(db: SQLiteDatabase) {
        db.execSQL(
            "CREATE TABLE app_log_import (id INTEGER PRIMARY KEY CHECK(id = 1), through_time INTEGER NOT NULL)"
        )
    }

    fun append(entry: ComponentLog.Entry) {
        val db = writableDatabase
        db.transaction {
            insert(db, entry)
            trim(db)
        }
    }

    /**
     * Persist reports and the import cursor together; restarts never replay an already consumed
     * exit.
     */
    fun importProcessExits(read: (Long) -> AppExitImport) {
        val db = writableDatabase
        val after =
            db.rawQuery("SELECT through_time FROM app_log_import WHERE id = 1", null).use {
                if (it.moveToFirst()) it.getLong(0) else 0L
            }
        // Android history and optional trace I/O must not hold the SQLite write transaction.
        val batch = read(after)
        if (batch.through <= after) return
        db.transaction {
            for (entry in batch.entries) insert(db, entry)
            val values =
                ContentValues().apply {
                    put("id", 1)
                    put("through_time", batch.through)
                }
            db.insertWithOnConflict("app_log_import", null, values, SQLiteDatabase.CONFLICT_REPLACE)
                .also { check(it != -1L) { "Could not persist process exit import cursor" } }
            trim(db)
        }
    }

    private fun insert(db: SQLiteDatabase, entry: ComponentLog.Entry) {
        val values =
            ContentValues().apply {
                put("time", entry.time)
                put("message", entry.message)
            }
        db.insertOrThrow("app_log", null, values)
    }

    private fun trim(db: SQLiteDatabase) {
        db.execSQL(
            "DELETE FROM app_log WHERE id <= (SELECT id FROM app_log ORDER BY id DESC LIMIT 1 OFFSET ${ComponentLog.LOCAL_LIMIT})"
        )
    }

    fun load(): List<ComponentLog.Entry> {
        val rows = ArrayList<ComponentLog.Entry>()
        readableDatabase.rawQuery("SELECT time, message FROM app_log ORDER BY id ASC", null).use {
            cursor ->
            while (cursor.moveToNext()) {
                rows.add(
                    ComponentLog.Entry(
                        cursor.getLong(0),
                        ComponentLog.GUI,
                        cursor.getString(1),
                        rows.size.toLong() - ComponentLog.LOCAL_LIMIT,
                        "log.message",
                    )
                )
            }
        }
        return rows
    }
}
