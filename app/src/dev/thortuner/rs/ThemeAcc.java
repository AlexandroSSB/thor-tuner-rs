package dev.thortuner.rs;

import android.app.WallpaperColors;
import android.app.WallpaperManager;
import android.content.Context;
import android.content.SharedPreferences;
import java.util.Locale;

// Dynamic app-wide accent + surface palette backed by Rust thor-core::theme.
final class ThemeAcc {
    private static volatile String curName = "orange";
    private static volatile String curSurface = "oled";
    private static volatile int curColor = 0xFFFF8A33;
    private static boolean loaded = false;

    static void init(Context ctx) {
        if (loaded || ctx == null) return;
        loaded = true;
        SharedPreferences p = ctx.getSharedPreferences("rs_prefs", Context.MODE_PRIVATE);
        curSurface = normSurface(p.getString("theme_surface", "oled"));
        applyInternal(ctx, p.getString("theme_name", "orange"));
    }

    static boolean set(Context ctx, String name) {
        if (name == null || name.isEmpty()) return false;
        String norm = name.trim().toLowerCase(Locale.US);
        int prevColor = curColor;
        boolean nameChanged = !norm.equals(curName);
        applyInternal(ctx, norm);
        if (ctx != null) {
            ctx.getSharedPreferences("rs_prefs", Context.MODE_PRIVATE)
                    .edit().putString("theme_name", norm).apply();
        }
        return nameChanged || curColor != prevColor;
    }

    static boolean setSurface(Context ctx, String surface) {
        if (surface == null || surface.isEmpty()) return false;
        String norm = normSurface(surface);
        if (norm.equals(curSurface)) return false;
        curSurface = norm;
        applySurfaceTokens();
        if (ctx != null) {
            ctx.getSharedPreferences("rs_prefs", Context.MODE_PRIVATE)
                    .edit().putString("theme_surface", norm).apply();
        }
        return true;
    }

    // Re-resolves dynamic "material" accent after overlay teardown / configuration change.
    static boolean refresh(Context ctx) {
        if (ctx == null || !"material".equals(curName)) return false;
        int prev = curColor;
        applyInternal(ctx, curName);
        return curColor != prev;
    }

    static String name() { return curName; }
    static String surface() { return curSurface; }
    static String signature() { return curName + "|" + curSurface + "|" + curColor; }
    static int accent() { return curColor; }
    static int accent(Context ctx) { init(ctx); return curColor; }

    static String hex6() {
        return String.format(Locale.US, "%06x", curColor & 0x00FFFFFF);
    }

    static int onAccent() {
        return ThorCore.LOADED ? ThorCore.onAccentColor(curColor) : 0xFF000000;
    }

    static int colorFor(Context ctx, String name) {
        if (name == null) return 0xFFFF8A33;
        String norm = name.trim().toLowerCase(Locale.US);
        if ("material".equals(norm) && ctx != null) {
            if (android.os.Build.VERSION.SDK_INT >= 31) {
                try {
                    int sys = ctx.getColor(android.R.color.system_accent1_200);
                    if ((sys & 0x00FFFFFF) != 0) return 0xFF000000 | sys;
                } catch (Throwable ignored) { }
            }
            try {
                WallpaperManager wm = WallpaperManager.getInstance(ctx);
                WallpaperColors wc = wm != null ? wm.getWallpaperColors(WallpaperManager.FLAG_SYSTEM) : null;
                if (wc != null && wc.getPrimaryColor() != null) {
                    return 0xFF000000 | wc.getPrimaryColor().toArgb();
                }
            } catch (Throwable ignored) { }
        }
        if (ThorCore.LOADED) return ThorCore.accentColor(norm);
        String h = norm.startsWith("#") ? norm.substring(1) : norm;
        if (h.length() == 6) {
            try { return 0xFF000000 | Integer.parseInt(h, 16); } catch (Throwable ignored) { }
        }
        return 0xFFFF8A33;
    }

    private static String normSurface(String s) {
        if (s == null) return "oled";
        String n = s.trim().toLowerCase(Locale.US);
        if ("tinted".equals(n) || "slate".equals(n)) return n;
        return "oled";
    }

    private static void applyInternal(Context ctx, String name) {
        curName = name;
        curColor = colorFor(ctx, name);
        applySurfaceTokens();
    }

    private static void applySurfaceTokens() {
        int[] cols = new int[5];
        if (ThorCore.LOADED) {
            ThorCore.surfaceColors(curColor, curSurface, cols);
            if ((cols[2] & 0xFF000000) != 0) {
                VoimaStyle.applySurface(cols[0], cols[1], cols[2], cols[3], cols[4]);
                return;
            }
        }
        if ("tinted".equals(curSurface)) {
            VoimaStyle.applySurface(
                    0xFF000000,
                    VoimaStyle.tintBg(0xFF060608, curColor, 0.035f),
                    VoimaStyle.tintBg(0xFF121216, curColor, 0.07f),
                    VoimaStyle.tintBg(0xFF1C1C23, curColor, 0.11f),
                    VoimaStyle.tintBg(0xFF282834, curColor, 0.17f));
        } else if ("slate".equals(curSurface)) {
            VoimaStyle.applySurface(
                    VoimaStyle.tintBg(0xFF0B0C10, curColor, 0.04f),
                    VoimaStyle.tintBg(0xFF101219, curColor, 0.055f),
                    VoimaStyle.tintBg(0xFF181B24, curColor, 0.075f),
                    VoimaStyle.tintBg(0xFF232734, curColor, 0.105f),
                    VoimaStyle.tintBg(0xFF333849, curColor, 0.15f));
        } else {
            VoimaStyle.applySurface(0xFF000000, 0xFF060608, 0xFF121216, 0xFF1C1C23, 0xFF282834);
        }
    }
}
