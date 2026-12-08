package dev.yoloforge.mobile;

import android.app.Application;
import org.json.JSONObject;

public final class YoloApplication extends Application {
    @Override public void onCreate() {
        super.onCreate();
        // Retire only the old notification state; keep credentials and answer drafts.
        try {
            Vault vault = new Vault(this);
            JSONObject credentials = vault.get("credentials");
            if (credentials != null && credentials.has("push_login")) {
                credentials.remove("push_login");
                vault.put("credentials", credentials);
            }
            vault.put("inbox-push-enabled", null);
            vault.put("inbox-push-binding", null);
        } catch (Exception failure) {
            android.util.Log.w("YoloForge", "Could not clear retired push settings", failure);
        }
        deleteSharedPreferences("events");
        var notifications = getSystemService(android.app.NotificationManager.class);
        for (var entry : notifications.getActiveNotifications()) {
            if (entry.getTag() != null && (entry.getTag().startsWith("inbox-push:") || entry.getId() == 2))
                notifications.cancel(entry.getTag(), entry.getId());
        }
        notifications.deleteNotificationChannel("questions");
        notifications.deleteNotificationChannel("inbox");
    }
}
