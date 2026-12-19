package dev.yoloforge.mobile;

import java.util.HashMap;
import java.util.HashSet;
import java.util.Map;
import java.util.Set;

/** Optimistic visibility, scoped by Factory endpoint and Intent id. */
final class OverviewDismissals {
    private final Set<String> hidden = new HashSet<>();
    private final Set<String> returning = new HashSet<>();
    private final Map<String, String> errors = new HashMap<>();

    void begin(String key) {
        hidden.add(key);
        returning.remove(key);
        errors.remove(key);
    }

    void failed(String key, String error) {
        if (hidden.remove(key)) returning.add(key);
        errors.put(key, error);
    }

    void succeeded(String key) { begin(key); }
    boolean hidden(String key) { return hidden.contains(key); }
    boolean takeReturn(String key) { return returning.remove(key); }
    String error(String key) { return errors.get(key); }
}
