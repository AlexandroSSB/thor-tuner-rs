package dev.thortuner.rs;

import java.util.Locale;

// Thin shim over Rust thor-core::i18n (452 compile-time EN -> ES entries, zero HashMap alloc).
final class I18n {
    static boolean isEs() {
        String lang = Locale.getDefault().getLanguage();
        return "es".equalsIgnoreCase(lang);
    }

    static String t(String en, String es) {
        return isEs() ? es : en;
    }

    static String tr(String en) {
        if (!isEs() || en == null) return en;
        return ThorCore.LOADED ? ThorCore.tr(en, true) : en;
    }

    static String boundLabel(String b) {
        if (b == null || b.isEmpty()) return "";
        return ThorCore.LOADED ? ThorCore.boundLabel(b, isEs()) : b;
    }

    static String limitLabel(int c) {
        return ThorCore.LOADED ? ThorCore.limitLabel(c, isEs()) : (isEs() ? "máx. " + c + "°" : "limit " + c + "°");
    }

    static String busyLabel(int pct) {
        return ThorCore.LOADED ? ThorCore.busyLabel(pct, isEs()) : (isEs() ? pct + "% uso" : pct + "% busy");
    }
}
