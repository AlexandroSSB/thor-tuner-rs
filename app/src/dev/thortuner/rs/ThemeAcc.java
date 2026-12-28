package dev.thortuner.rs;

import android.content.Context;
import android.content.SharedPreferences;

// Dynamic app-wide accent color backed by Rust thor-core::theme.
final class ThemeAcc {
    private static volatile String curName = "orange";
    private static volatile int curColor = 0xFFFF8A33;
    private static boolean loaded = false;

    static void init(Context ctx) {
        if (loaded || ctx == null) return;
        loaded = true;
        SharedPreferences p = ctx.getSharedPreferences("rs_prefs", Context.MODE_PRIVATE);
        applyInternal(ctx, p.getString("theme_name", "orange"));
    }

    static boolean set(Context ctx, String name) {
        if (name == null || name.isEmpty()) return false;
        String norm = name.trim().toLowerCase(java.util.Locale.US);
        boolean changed = !norm.equals(curName);
        applyInternal(ctx, norm);
        if (ctx != null) {
            ctx.getSharedPreferences("rs_prefs", Context.MODE_PRIVATE)
                    .edit().putString("theme_name", norm).apply();
        }
        return changed;
    }

    static String name() { return curName; }
    static int accent() { return curColor; }
    static int accent(Context ctx) { init(ctx); return curColor; }

    static int onAccent() {
        return ThorCore.LOADED ? ThorCore.onAccentColor(curColor) : 0xFF000000;
    }

    static int colorFor(Context ctx, String name) {
        if (name == null) return 0xFFFF8A33;
        String norm = name.trim().toLowerCase(java.util.Locale.US);
        if ("material".equals(norm) && ctx != null && android.os.Build.VERSION.SDK_INT >= 31) {
            try {
                int sys = ctx.getColor(android.R.color.system_accent1_200);
                if ((sys & 0x00FFFFFF) != 0) return 0xFF000000 | sys;
            } catch (Throwable ignored) { }
        }
        return ThorCore.LOADED ? ThorCore.accentColor(norm) : 0xFFFF8A33;
    }

    private static void applyInternal(Context ctx, String name) {
        curName = name;
        curColor = colorFor(ctx, name);
    }
}
