package dev.thortuner.rs;

import android.app.Activity;
import android.content.Intent;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.drawable.GradientDrawable;
import android.net.Uri;
import android.os.Handler;
import android.os.StrictMode;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.Switch;
import android.widget.TextView;
import android.widget.Toast;
import java.io.File;
import java.util.concurrent.ExecutorService;
import org.json.JSONArray;
import org.json.JSONObject;

// Modular Phase 3 native OLED pages: System & Themes, Frosty, Apps Manager, Gallery.
final class PagesExt {
    private static final int TXT = VoimaStyle.TXT;
    private static final int MUTED = VoimaStyle.MUTED;

    private static int cardCol() { return VoimaStyle.CARD; }
    private static int acc() { return ThemeAcc.accent(); }
    private static int onAcc() { return ThemeAcc.onAccent(); }

    interface Refresh {
        void reload(String page);
        void sendCfg(String key, String val);
    }

    private static long lastThemeTapMs = 0;

    // ---- 1. System & Themes + Backup + Android System Settings (zero duplicates with Audio/Display/Controls) ----
    static void buildSystem(Activity act, LinearLayout root, DaemonClient client, ExecutorService io,
                            Handler ui, int dp, JSONObject lastStatus, Refresh ref) {
        boolean isAyn = lastStatus != null && lastStatus.optJSONObject("cfg") != null
                && "ayn".equals(lastStatus.optJSONObject("cfg").optString("engine_mode", "thor"));
        // Optional AYN Thor compatibility switch (off by default)
        LinearLayout aynOpt = card(act, "AYN mode", dp);
        LinearLayout aoRow = row(act, dp);
        LinearLayout aoTxt = col(act);
        aoTxt.addView(text(act, "AYN Thor options (optional)", 14, TXT, true));
        aoTxt.addView(text(act, "Off by default. Enables stock AYN profiles and quick controls.", 12, MUTED, false));
        aoRow.addView(aoTxt, weight1());
        Switch aoSw = new Switch(act);
        aoSw.setChecked(isAyn);
        aoSw.setDefaultFocusHighlightEnabled(false);
        aoSw.setOnCheckedChangeListener((b, chk) -> ref.sendCfg("engine_mode", chk ? "ayn" : "thor"));
        aoRow.addView(aoSw);
        aynOpt.addView(aoRow);
        root.addView(aynOpt);

        // Appearance & Themes card
        LinearLayout thCard = card(act, "Appearance & Themes", dp);
        TextView thLoading = text(act, "Loading system settings...", 12, MUTED, false);
        thCard.addView(thLoading);
        root.addView(thCard);

        // Backup & Restore card (clean 2x2 grid so Spanish labels never clip)
        LinearLayout bkCard = card(act, "Backup & Restore", dp);
        bkCard.addView(text(act, "Save or restore both Thor Tuner & AYN Thor profiles, learned clocks, per-game overrides and lists (/sdcard/Download/ThorTunerRS_backup.tar.gz)", 12, MUTED, false));
        LinearLayout bkRow1 = row(act, dp);
        addBtnWeight(bkRow1, act, "Backup Settings", acc(), onAcc(), dp,
                v -> runRpc(act, client, io, ui, "BACKUP", null), false);
        addBtnWeight(bkRow1, act, "Restore Backup", 0xFF1A1A24, TXT, dp,
                v -> runRpc(act, client, io, ui, "RESTORE", () -> ref.reload("system")), true);
        bkCard.addView(bkRow1);
        LinearLayout bkRow2 = row(act, dp);
        addBtnWeight(bkRow2, act, "Setup Wizard", 0xFF1A1A24, TXT, dp,
                v -> { if (act instanceof MainActivity) ((MainActivity) act).showSetupWizard(); }, false);
        addBtnWeight(bkRow2, act, "Media Island Access", 0xFF1A1A24, TXT, dp, v -> {
            try {
                act.startActivity(new Intent("android.settings.ACTION_NOTIFICATION_LISTENER_SETTINGS"));
            } catch (Throwable t) {
                Toast.makeText(act, "Unavailable", Toast.LENGTH_SHORT).show();
            }
        }, true);
        bkCard.addView(bkRow2);
        root.addView(bkCard);

        // Android System Settings card
        LinearLayout syCard = card(act, "Android System Settings", dp);
        TextView syLoading = text(act, "Reading global/system/secure settings...", 12, MUTED, false);
        syCard.addView(syLoading);
        root.addView(syCard);

        io.execute(() -> {
            JSONObject r = client.call("SYS_GET");
            ui.post(() -> {
                thCard.removeView(thLoading);
                syCard.removeView(syLoading);
                JSONObject s = r != null ? r.optJSONObject("sys") : null;
                if (s == null) {
                    thCard.addView(text(act, "Daemon offline", 13, 0xFFFF5A4F, true));
                    return;
                }

                String curTh = s.optString("theme", ThemeAcc.name());
                JSONObject liveCfg = lastStatus != null ? lastStatus.optJSONObject("cfg") : null;
                String curStyle = liveCfg != null ? liveCfg.optString("theme_style", "amoled") : "amoled";
                String curSurf = liveCfg != null ? liveCfg.optString("theme_surface", ThemeAcc.surface()) : ThemeAcc.surface();
                boolean curSys = liveCfg == null || !"0".equals(liveCfg.optString("theme_sys", "1"));
                boolean curSyncLed = liveCfg != null && "1".equals(liveCfg.optString("theme_sync_led", "0"));

                // Visual color swatch grid (2 rows x 5 presets + Custom Color toggle)
                final String[][] presetRows = {
                    {"oled", "blue", "cyan", "green", "purple"},
                    {"pink", "red", "orange", "gold", "material"}
                };
                final String[][] labelRows = {
                    {"OLED", "Blue", "Cyan", "Green", "Purple"},
                    {"Pink", "Red", "Orange", "Gold", "Material"}
                };
                final java.util.List<LinearLayout> swCells = new java.util.ArrayList<>();
                final java.util.List<TextView> swLabels = new java.util.ArrayList<>();
                final java.util.List<String> swVals = new java.util.ArrayList<>();

                final Runnable[] styleSwatches = new Runnable[1];
                final String[] activeTh = {curTh};
                styleSwatches[0] = () -> {
                    for (int j = 0; j < swCells.size(); j++) {
                        boolean sel = swVals.get(j).equalsIgnoreCase(activeTh[0]);
                        swCells.get(j).setBackground(sel
                                ? VoimaStyle.pill(VoimaStyle.tintBg(VoimaStyle.CHIP, acc(), 0.28f), acc(), 2 * dp, 14 * dp)
                                : VoimaStyle.card(VoimaStyle.CHIP, 14 * dp));
                        swLabels.get(j).setTextColor(sel ? TXT : VoimaStyle.SUB);
                    }
                };

                Pick thPick = val -> {
                    if (applyThemeDebounced(act, client, io, ui, val, null)) {
                        activeTh[0] = val;
                        styleSwatches[0].run();
                    }
                };

                for (int rIdx = 0; rIdx < 2; rIdx++) {
                    LinearLayout swRow = new LinearLayout(act);
                    swRow.setOrientation(LinearLayout.HORIZONTAL);
                    for (int cIdx = 0; cIdx < 5; cIdx++) {
                        final String tv = presetRows[rIdx][cIdx];
                        final String tl = labelRows[rIdx][cIdx];
                        LinearLayout cell = new LinearLayout(act);
                        cell.setOrientation(LinearLayout.VERTICAL);
                        cell.setGravity(Gravity.CENTER);
                        cell.setPadding(6 * dp, 9 * dp, 6 * dp, 9 * dp);
                        cell.setDefaultFocusHighlightEnabled(false);

                        int dotCol = ThemeAcc.colorFor(act, tv);
                        View dot = new View(act);
                        dot.setBackground(VoimaStyle.circleRing(dotCol, 0x33FFFFFF, dp));
                        LinearLayout.LayoutParams dlp = new LinearLayout.LayoutParams(22 * dp, 22 * dp);
                        dlp.bottomMargin = 5 * dp;
                        cell.addView(dot, dlp);

                        TextView lbl = text(act, tl, 11, VoimaStyle.SUB, true);
                        lbl.setGravity(Gravity.CENTER);
                        lbl.setSingleLine(true);
                        cell.addView(lbl);

                        cell.setOnClickListener(v -> thPick.onPick(tv));
                        VoimaStyle.attachPressScale(cell);
                        LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
                        if (cIdx > 0) clp.leftMargin = 6 * dp;
                        swRow.addView(cell, clp);
                        swCells.add(cell);
                        swLabels.add(lbl);
                        swVals.add(tv);
                    }
                    LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(
                            ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
                    if (rIdx > 0) rlp.topMargin = 6 * dp;
                    thCard.addView(swRow, rlp);
                }
                styleSwatches[0].run();

                // Custom Hex Color picker toggle
                final boolean[] showCustom = {curTh.startsWith("#")};
                LinearLayout custHdr = row(act, dp);
                LinearLayout.LayoutParams chLp = new LinearLayout.LayoutParams(
                        ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
                chLp.topMargin = 8 * dp;
                custHdr.addView(text(act, "Custom Color", 13, MUTED, true), weight1());
                final ColorPickerView[] cpRef = new ColorPickerView[1];
                final TextView custBtn = text(act, curTh.startsWith("#") ? curTh.toUpperCase(java.util.Locale.US) : "Custom", 11.5f,
                        showCustom[0] ? onAcc() : TXT, true);
                custBtn.setPadding(12 * dp, 6 * dp, 12 * dp, 6 * dp);
                custBtn.setBackground(VoimaStyle.card(showCustom[0] ? acc() : VoimaStyle.CHIP, 12 * dp));
                custBtn.setOnClickListener(v -> {
                    showCustom[0] = !showCustom[0];
                    if (cpRef[0] != null) cpRef[0].setVisibility(showCustom[0] ? View.VISIBLE : View.GONE);
                    custBtn.setBackground(VoimaStyle.card(showCustom[0] ? acc() : VoimaStyle.CHIP, 12 * dp));
                    custBtn.setTextColor(showCustom[0] ? onAcc() : TXT);
                });
                custHdr.addView(custBtn);
                thCard.addView(custHdr, chLp);

                ColorPickerView cp = new ColorPickerView(act, new String[]{"theme"}, new String[]{"Theme"},
                        ThemeAcc.hex6(), (slot, hex6, fin) -> {
                    String hexName = "#" + hex6;
                    custBtn.setText(hexName.toUpperCase(java.util.Locale.US));
                    if (fin) {
                        activeTh[0] = hexName;
                        ThemeAcc.set(act, hexName);
                        styleSwatches[0].run();
                        if (act instanceof MainActivity) ((MainActivity) act).onThemeAccentChanged();
                        runRpc(act, client, io, ui, "THEME_SET " + hexName, null);
                    }
                });
                cp.setVisibility(showCustom[0] ? View.VISIBLE : View.GONE);
                LinearLayout.LayoutParams cpLp = new LinearLayout.LayoutParams(
                        ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
                cpLp.topMargin = 6 * dp;
                cpRef[0] = cp;
                thCard.addView(cp, cpLp);

                // Surface Mode (Pure OLED / Tinted / Slate)
                TextView surfLbl = text(act, "Surface", 13, MUTED, true);
                surfLbl.setPadding(0, 12 * dp, 0, 6 * dp);
                thCard.addView(surfLbl);
                thCard.addView(segRow(act, new String[]{"oled", "tinted", "slate"},
                        new String[]{"Pure OLED", "Tinted", "Slate"}, curSurf, dp, val -> {
                    ThemeAcc.setSurface(act, val);
                    if (act instanceof MainActivity) ((MainActivity) act).onThemeAccentChanged();
                    ref.sendCfg("theme_surface", val);
                }));

                // Palette Style (AMOLED / Tonal / Vibrant)
                TextView stLbl = text(act, "Palette Style", 13, MUTED, true);
                stLbl.setPadding(0, 12 * dp, 0, 6 * dp);
                thCard.addView(stLbl);
                thCard.addView(segRow(act, new String[]{"amoled", "tonal", "vibrant"},
                        new String[]{"AMOLED", "Tonal", "Vibrant"}, curStyle, dp,
                        val -> ref.sendCfg("theme_style", val)));

                // Apply to Android System (Material You) toggle
                LinearLayout sysSwRow = row(act, dp);
                LinearLayout sysSwTxt = col(act);
                sysSwTxt.addView(text(act, "Apply to Android System (Material You)", 13.5f, TXT, true));
                sysSwTxt.addView(text(act, "Off = instant app & Manager theme without system overlay reload", 11.5f, MUTED, false));
                sysSwRow.addView(sysSwTxt, weight1());
                Switch sysSw = new Switch(act);
                sysSw.setChecked(curSys);
                sysSw.setDefaultFocusHighlightEnabled(false);
                sysSw.setOnCheckedChangeListener((b, chk) -> ref.sendCfg("theme_sys", chk ? "1" : "0"));
                sysSwRow.addView(sysSw);
                LinearLayout.LayoutParams ssrLp = new LinearLayout.LayoutParams(
                        ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
                ssrLp.topMargin = 6 * dp;
                thCard.addView(sysSwRow, ssrLp);

                // Sync Stick LEDs to Theme toggle
                LinearLayout ledSwRow = row(act, dp);
                LinearLayout ledSwTxt = col(act);
                ledSwTxt.addView(text(act, "Sync Stick LEDs to Theme", 13.5f, TXT, true));
                ledSwTxt.addView(text(act, "Automatically match joystick LED color to the active theme", 11.5f, MUTED, false));
                ledSwRow.addView(ledSwTxt, weight1());
                Switch ledSw = new Switch(act);
                ledSw.setChecked(curSyncLed);
                ledSw.setDefaultFocusHighlightEnabled(false);
                ledSw.setOnCheckedChangeListener((b, chk) -> ref.sendCfg("theme_sync_led", chk ? "1" : "0"));
                ledSwRow.addView(ledSw);
                thCard.addView(ledSwRow);

                // Animation scale (in-place seg highlight, no scroll-resetting page reload)
                syCard.addView(text(act, "Animation Scale", 13, MUTED, true));
                syCard.addView(segRow(act, new String[]{"0", "0.5", "1"}, new String[]{"Off", "0.5×", "1×"},
                        s.optString("anim", "1"), dp,
                        val -> runRpc(act, client, io, ui, "SYS_SET anim " + val, null)));

                // Font scale
                TextView ftLbl = text(act, "Font Scale", 13, MUTED, true);
                ftLbl.setPadding(0, 8 * dp, 0, 2 * dp);
                syCard.addView(ftLbl);
                syCard.addView(segRow(act, new String[]{"0.85", "1.0", "1.15", "1.3"}, new String[]{"Small", "Normal", "Large", "XL"},
                        s.optString("font", "1.0"), dp,
                        val -> runRpc(act, client, io, ui, "SYS_SET font " + val, null)));

                // Screen timeout
                TextView toLbl = text(act, "Screen Timeout", 13, MUTED, true);
                toLbl.setPadding(0, 8 * dp, 0, 2 * dp);
                syCard.addView(toLbl);
                syCard.addView(segRow(act, new String[]{"30000", "60000", "300000", "1800000"}, new String[]{"30s", "1m", "5m", "30m"},
                        s.optString("timeout", "60000"), dp,
                        val -> runRpc(act, client, io, ui, "SYS_SET timeout " + val, null)));

                String[][] toggles = {
                    {"night", "Dark Mode", "Force system dark theme"},
                    {"battpct", "Battery Percentage", "Show % in status bar"},
                    {"secs", "Clock Seconds", "Show seconds in status bar clock"},
                    {"stayon", "Stay Awake While Charging", "Keep display on when plugged in"},
                    {"haptic", "Haptic Feedback", "Vibration on taps & keys"},
                    {"touch", "Touch Sounds", "System click sounds"},
                    {"loc", "Location", "Enable/disable GPS location"}
                };
                for (String[] t : toggles) {
                    LinearLayout tr = row(act, dp);
                    LinearLayout tc = col(act);
                    tc.addView(text(act, t[1], 14, TXT, true));
                    tc.addView(text(act, t[2], 12, MUTED, false));
                    tr.addView(tc, weight1());
                    Switch sw = new Switch(act);
                    sw.setChecked("1".equals(s.optString(t[0], "0")));
                    sw.setDefaultFocusHighlightEnabled(false);
                    final String k = t[0];
                    sw.setOnCheckedChangeListener((b, chk) ->
                            runRpc(act, client, io, ui, "SYS_SET " + k + " " + (chk ? "1" : "0"), null));
                    tr.addView(sw);
                    syCard.addView(tr);
                }
            });
        });
    }

    // ---- 2. Frosty (Wi-Fi-Safe GMS & Kernel Optimizer) ----
    static void buildFrosty(Activity act, LinearLayout root, DaemonClient client, ExecutorService io,
                            Handler ui, int dp, Refresh ref) {
        LinearLayout c = card(act, "Frosty Optimizer (Wi-Fi 7 & Doze Safe)", dp);
        TextView loading = text(act, "Loading Frosty settings...", 12, MUTED, false);
        c.addView(loading);
        root.addView(c);

        io.execute(() -> {
            JSONObject r = client.call("FROSTY_GET");
            ui.post(() -> {
                c.removeView(loading);
                JSONObject fr = r != null ? r.optJSONObject("fr") : null;
                if (fr == null) {
                    c.addView(text(act, "Daemon offline", 13, 0xFFFF5A4F, true));
                    return;
                }
                String[][] sws = {
                    {"ENABLE_KERNEL_TWEAKS", "Kernel VM Tweaks", "Lower dirty ratios & faster writeback"},
                    {"ENABLE_BLUR_DISABLE", "Disable Window Blurs", "Saves GPU fill-rate in menus & overlays"},
                    {"ENABLE_LOG_KILLING", "Suppress Verbose Logs", "Silence background logcat churn"},
                    {"ENABLE_RAM_OPTIMIZER", "RAM Optimizer", "Tune swappiness, vfs_cache_pressure & watermark"},
                    {"MULTITASK_ENABLED", "Multitask Process Cap", "Control max cached background apps"},
                    {"SOO_KILL_SENSORS", "Screen-Off Sensor Save", "Keep Wi-Fi/BT/Doze deadlock-free"},
                    {"DISABLE_TELEMETRY", "Freeze GMS Telemetry", "Disable analytics/tracking services"},
                    {"DISABLE_BACKGROUND", "Freeze GMS Background", "Reduce idle Google wakeups"},
                    {"DISABLE_LOCATION", "Freeze GMS Location", "Disable background fused polling"},
                    {"DISABLE_PAYMENTS", "Freeze Google Wallet", "Disable NFC/Wallet background"},
                    {"DISABLE_WEARABLES", "Freeze Wear OS", "Disable unused watch sync"},
                    {"DISABLE_GAMES", "Freeze Play Games", "Disable unused Play Games background"}
                };
                for (String[] item : sws) {
                    LinearLayout tr = row(act, dp);
                    LinearLayout tc = col(act);
                    tc.addView(text(act, item[1], 14, TXT, true));
                    tc.addView(text(act, item[2], 12, MUTED, false));
                    tr.addView(tc, weight1());
                    Switch sw = new Switch(act);
                    sw.setChecked("1".equals(fr.optString(item[0], "0")));
                    sw.setDefaultFocusHighlightEnabled(false);
                    final String k = item[0];
                    sw.setOnCheckedChangeListener((b, chk) ->
                            runRpc(act, client, io, ui, "FROSTY_SET " + k + " " + (chk ? "1" : "0"), null));
                    tr.addView(sw);
                    c.addView(tr);
                }

                TextView rLbl = text(act, "RAM Optimizer Level", 13, MUTED, true);
                rLbl.setPadding(0, 8 * dp, 0, 2 * dp);
                c.addView(rLbl);
                c.addView(segRow(act, new String[]{"moderate", "maximum"}, new String[]{"Moderate", "Maximum"},
                        fr.optString("RAM_OPT_LEVEL", "moderate"), dp,
                        val -> runRpc(act, client, io, ui, "FROSTY_SET RAM_OPT_LEVEL " + val, null)));

                TextView mLbl = text(act, "Multitask Profile", 13, MUTED, true);
                mLbl.setPadding(0, 8 * dp, 0, 2 * dp);
                c.addView(mLbl);
                c.addView(segRow(act, new String[]{"performance", "balanced", "powersaving"},
                        new String[]{"Performance (48)", "Balanced (32)", "Power Save (20)"},
                        fr.optString("MULTITASK_PROFILE", "performance"), dp,
                        val -> runRpc(act, client, io, ui, "FROSTY_SET MULTITASK_PROFILE " + val, null)));
            });
        });
    }

    // ---- 3. Apps Manager (User / System / Removed + Backup & Restore) ----
    private static String appsTab = "user";

    static void buildApps(Activity act, LinearLayout root, DaemonClient client, ExecutorService io,
                          Handler ui, int dp, Refresh ref) {
        LinearLayout c = card(act, "Apps Manager (Safe Backup & Restore)", dp);
        c.addView(segRow(act, new String[]{"user", "sys", "removed"},
                new String[]{"User Apps", "System Apps", "Removed Backups"}, appsTab, dp,
                val -> { appsTab = val; ref.reload("apps"); }));
        TextView loading = text(act, "Loading packages...", 12, MUTED, false);
        loading.setPadding(0, 10 * dp, 0, 0);
        c.addView(loading);
        root.addView(c);

        final boolean showRem = "removed".equals(appsTab);
        final boolean showSys = "sys".equals(appsTab);
        io.execute(() -> {
            JSONObject r = client.call(showRem ? "APPS_REMOVED" : "APPS_LIST");
            ui.post(() -> {
                c.removeView(loading);
                if (r == null || !r.optBoolean("ok")) {
                    c.addView(text(act, "Daemon offline", 13, 0xFFFF5A4F, true));
                    return;
                }
                if (showRem) {
                    JSONArray list = r.optJSONArray("removed");
                    if (list == null || list.length() == 0) {
                        c.addView(text(act, "No removed app backups.", 13, MUTED, false));
                        return;
                    }
                    for (int i = 0; i < list.length(); i++) {
                        JSONObject it = list.optJSONObject(i);
                        if (it == null) continue;
                        final String pkg = it.optString("pkg");
                        LinearLayout rw = row(act, dp);
                        LinearLayout tc = col(act);
                        tc.addView(text(act, it.optString("label", pkg), 13, TXT, true));
                        tc.addView(text(act, pkg + " · " + (it.optBoolean("sys") ? "System" : "User") + " · " + it.optLong("kb") + " KB", 11, MUTED, false));
                        rw.addView(tc, weight1());
                        addBtn(rw, act, "Restore", acc(), onAcc(), dp,
                                v -> runRpc(act, client, io, ui, "APPS_RESTORE " + pkg, () -> ref.reload("apps")), false);
                        addBtn(rw, act, "Forget", 0xFF2A1818, 0xFFFF6B6B, dp,
                                v -> runRpc(act, client, io, ui, "APPS_FORGET " + pkg, () -> ref.reload("apps")), true);
                        c.addView(rw);
                    }
                } else {
                    JSONArray list = r.optJSONArray("apps");
                    int shown = 0;
                    if (list != null) {
                        for (int i = 0; i < list.length() && shown < 100; i++) {
                            JSONObject it = list.optJSONObject(i);
                            if (it == null || it.optBoolean("sys") != showSys) continue;
                            shown++;
                            final String pkg = it.optString("pkg");
                            boolean prot = it.optBoolean("prot", false);
                            boolean bg = it.optBoolean("bg", true);
                            LinearLayout rw = row(act, dp);
                            LinearLayout tc = col(act);
                            tc.addView(text(act, pkg, 13, TXT, true));
                            tc.addView(text(act, (prot ? I18n.t("Protected · ", "Protegida · ") : "") + "BG: " + I18n.t(bg ? "Allowed" : "Restricted", bg ? "Permitido" : "Limitado"), 11,
                                    prot ? 0xFF34D399 : MUTED, false));
                            rw.addView(tc, weight1());
                            if (!prot) {
                                addBtn(rw, act, bg ? "Limit BG" : "Allow BG", 0xFF1A1A24, TXT, dp,
                                        v -> runRpc(act, client, io, ui, "APPS_BG " + pkg + (bg ? " 0" : " 1"), () -> ref.reload("apps")), false);
                                addBtn(rw, act, "Stop", 0xFF1A1A24, TXT, dp,
                                        v -> runRpc(act, client, io, ui, "APPS_STOP " + pkg, null), true);
                                addBtn(rw, act, "Remove", 0xFF2A1818, 0xFFFF6B6B, dp,
                                        v -> runRpc(act, client, io, ui, "APPS_REMOVE " + pkg, () -> ref.reload("apps")), true);
                            }
                            c.addView(rw);
                        }
                    }
                    if (shown == 0) c.addView(text(act, "No packages found.", 13, MUTED, false));
                }
            });
        });
    }

    // ---- 4. Gallery (Screenshots & Videos) ----
    static void buildGallery(Activity act, LinearLayout root, DaemonClient client, ExecutorService io,
                             Handler ui, int dp, Refresh ref) {
        StrictMode.setVmPolicy(new StrictMode.VmPolicy.Builder().build());
        LinearLayout c = card(act, null, dp);
        LinearLayout hdr = row(act, dp);
        hdr.addView(text(act, "Screenshots & Clips", 15, TXT, true), weight1());
        addBtn(hdr, act, "Refresh", 0xFF1A1A24, TXT, dp, v -> ref.reload("capture"), false);
        c.addView(hdr);

        TextView loading = text(act, "Scanning /sdcard/Pictures/Screenshots & /sdcard/Movies...", 12, MUTED, false);
        c.addView(loading);
        root.addView(c);

        io.execute(() -> {
            JSONObject r = client.call("GALLERY_LIST");
            ui.post(() -> {
                c.removeView(loading);
                JSONArray list = r != null ? r.optJSONArray("items") : null;
                if (list == null || list.length() == 0) {
                    c.addView(text(act, "No screenshots yet. Tap Take Screenshot to capture Display 0.", 13, MUTED, false));
                    return;
                }
                for (int i = 0; i < Math.min(list.length(), 40); i++) {
                    JSONObject it = list.optJSONObject(i);
                    if (it == null) continue;
                    final String path = it.optString("path");
                    final boolean isVid = it.optBoolean("video", false);

                    LinearLayout rw = row(act, dp);
                    rw.setBackground(pill(0xFF14141C, 0xFF262634, 10 * dp));
                    rw.setPadding(8 * dp, 8 * dp, 10 * dp, 8 * dp);
                    LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
                    rlp.bottomMargin = 8 * dp;

                    LinearLayout.LayoutParams tlp = new LinearLayout.LayoutParams(88 * dp, 50 * dp);
                    tlp.rightMargin = 10 * dp;
                    if (!isVid) {
                        ImageView thumb = new ImageView(act);
                        thumb.setScaleType(ImageView.ScaleType.CENTER_CROP);
                        thumb.setBackgroundColor(0xFF1E1E28);
                        rw.addView(thumb, tlp);
                        io.execute(() -> {
                            try {
                                BitmapFactory.Options opts = new BitmapFactory.Options();
                                opts.inSampleSize = 8;
                                Bitmap bm = BitmapFactory.decodeFile(path, opts);
                                if (bm != null) ui.post(() -> thumb.setImageBitmap(bm));
                            } catch (Throwable ignored) { }
                        });
                    } else {
                        String vLbl = path.toLowerCase(java.util.Locale.US).endsWith(".h264") ? "▶ H264" : "▶ MP4";
                        TextView vBadge = text(act, vLbl, 12, acc(), true);
                        vBadge.setGravity(Gravity.CENTER);
                        vBadge.setBackground(VoimaStyle.card(0xFF1E1E28, 10 * dp));
                        rw.addView(vBadge, tlp);
                    }

                    LinearLayout tc = col(act);
                    tc.addView(text(act, it.optString("name"), 13, TXT, true));
                    tc.addView(text(act, it.optString("folder") + " · " + it.optLong("size_kb") + " KB", 11, MUTED, false));
                    rw.addView(tc, weight1());

                    addBtn(rw, act, "Open", 0xFF1A1A24, TXT, dp, v -> openMedia(act, path, isVid, Intent.ACTION_VIEW), false);
                    addBtn(rw, act, "Share", 0xFF1A1A24, TXT, dp, v -> openMedia(act, path, isVid, Intent.ACTION_SEND), true);
                    addBtn(rw, act, "Delete", 0xFF2A1818, 0xFFFF6B6B, dp, v -> {
                        c.removeView(rw);
                        runRpc(act, client, io, ui, "GALLERY_DEL " + path, null);
                    }, true);
                    c.addView(rw, rlp);
                }
            });
        });
    }

    private static Uri resolveMediaUri(Activity act, String path) {
        try {
            Uri ext = android.provider.MediaStore.Files.getContentUri("external");
            try (android.database.Cursor cur = act.getContentResolver().query(
                    ext, new String[]{android.provider.MediaStore.MediaColumns._ID},
                    android.provider.MediaStore.MediaColumns.DATA + "=?",
                    new String[]{path}, null)) {
                if (cur != null && cur.moveToFirst()) {
                    long id = cur.getLong(0);
                    return android.content.ContentUris.withAppendedId(ext, id);
                }
            }
        } catch (Throwable ignored) { }
        return Uri.fromFile(new File(path));
    }

    private static void openMedia(Activity act, String path, boolean isVid, String action) {
        try {
            String low = path != null ? path.toLowerCase(java.util.Locale.US) : "";
            String mime = isVid
                    ? (low.endsWith(".h264") ? "video/*" : "video/mp4")
                    : ((low.endsWith(".jpg") || low.endsWith(".jpeg")) ? "image/jpeg" : "image/png");
            Uri uri = resolveMediaUri(act, path);
            Intent i = new Intent(action);
            if (Intent.ACTION_SEND.equals(action)) {
                i.setType(mime);
                i.putExtra(Intent.EXTRA_STREAM, uri);
            } else {
                i.setDataAndType(uri, mime);
            }
            i.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_ACTIVITY_NEW_TASK);
            act.startActivity(i);
        } catch (Throwable t) {
            Toast.makeText(act, "Open failed: " + t.getMessage(), Toast.LENGTH_SHORT).show();
        }
    }

    private static boolean applyThemeDebounced(Activity act, DaemonClient client, ExecutorService io,
                                               Handler ui, String val, Runnable after) {
        long now = android.os.SystemClock.elapsedRealtime();
        if (now - lastThemeTapMs < 400) return false;
        lastThemeTapMs = now;
        ThemeAcc.set(act, val);
        if (act instanceof MainActivity) {
            ((MainActivity) act).onThemeAccentChanged();
        }
        Runnable postHook = () -> {
            if ("material".equals(val)) {
                ui.postDelayed(() -> {
                    if (ThemeAcc.refresh(act) && act instanceof MainActivity) {
                        ((MainActivity) act).onThemeAccentChanged();
                    }
                }, 550);
            }
            if (after != null) after.run();
        };
        runRpc(act, client, io, ui, "THEME_SET " + val, postHook);
        return true;
    }

    private static void runRpc(Activity act, DaemonClient client, ExecutorService io, Handler ui, String cmd, Runnable after) {
        io.execute(() -> {
            JSONObject r = client.call(cmd);
            final String msg = r != null && r.optBoolean("ok")
                    ? r.optString("msg", "Done")
                    : "Error: " + (r != null ? r.optString("err") : "offline");
            ui.post(() -> {
                Toast.makeText(act, I18n.tr(msg), Toast.LENGTH_SHORT).show();
                if (after != null) after.run();
            });
        });
    }

    interface Pick { void onPick(String val); }

    private static boolean segMatch(String a, String b) {
        if (a == null || b == null) return false;
        if (a.equals(b)) return true;
        try {
            return Math.abs(Float.parseFloat(a) - Float.parseFloat(b)) < 0.001f;
        } catch (Throwable ignored) {
            return false;
        }
    }

    private static LinearLayout segRow(Activity act, String[] vals, String[] labels, String cur, int dp, Pick pick) {
        LinearLayout seg = new LinearLayout(act);
        seg.setOrientation(LinearLayout.HORIZONTAL);
        final TextView[] btns = new TextView[vals.length];
        for (int i = 0; i < vals.length; i++) {
            final int idx = i;
            final String v = vals[i];
            boolean on = segMatch(v, cur);
            TextView b = text(act, labels[i], 12, on ? onAcc() : TXT, true);
            b.setGravity(Gravity.CENTER);
            b.setPadding(10 * dp, 9 * dp, 10 * dp, 9 * dp);
            b.setBackground(VoimaStyle.card(on ? acc() : VoimaStyle.CHIP, 14 * dp));
            b.setDefaultFocusHighlightEnabled(false);
            b.setOnClickListener(view -> {
                for (int j = 0; j < btns.length; j++) {
                    boolean sel = (j == idx);
                    btns[j].setBackground(VoimaStyle.card(sel ? acc() : VoimaStyle.CHIP, 14 * dp));
                    btns[j].setTextColor(sel ? onAcc() : TXT);
                }
                pick.onPick(v);
            });
            LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
            if (i > 0) lp.leftMargin = 6 * dp;
            seg.addView(b, lp);
            btns[i] = b;
        }
        return seg;
    }

    private static void addBtnWeight(LinearLayout parent, Activity act, String lbl, int fill, int col, int dp,
                                     View.OnClickListener click, boolean gap) {
        TextView b = text(act, lbl, 12, col, true);
        b.setGravity(Gravity.CENTER);
        b.setPadding(10 * dp, 9 * dp, 10 * dp, 9 * dp);
        b.setBackground(VoimaStyle.card(fill == 0xFF1A1A24 ? VoimaStyle.CHIP : fill, 14 * dp));
        b.setDefaultFocusHighlightEnabled(false);
        b.setOnClickListener(click);
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
        if (gap) lp.leftMargin = 8 * dp;
        parent.addView(b, lp);
    }

    private static void addBtn(LinearLayout parent, Activity act, String lbl, int fill, int col, int dp,
                               View.OnClickListener click, boolean gap) {
        TextView b = text(act, lbl, 12, col, true);
        b.setGravity(Gravity.CENTER);
        b.setPadding(12 * dp, 8 * dp, 12 * dp, 8 * dp);
        b.setBackground(VoimaStyle.card(fill == 0xFF1A1A24 ? VoimaStyle.CHIP : fill, 14 * dp));
        b.setDefaultFocusHighlightEnabled(false);
        b.setOnClickListener(click);
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        if (gap) lp.leftMargin = 6 * dp;
        parent.addView(b, lp);
    }

    private static LinearLayout card(Activity act, String title, int dp) {
        LinearLayout c = new LinearLayout(act);
        c.setOrientation(LinearLayout.VERTICAL);
        c.setBackground(VoimaStyle.card(cardCol(), 22 * dp));
        c.setPadding(18 * dp, 16 * dp, 18 * dp, 16 * dp);
        c.setDefaultFocusHighlightEnabled(false);
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        lp.bottomMargin = 14 * dp;
        c.setLayoutParams(lp);
        if (title != null) {
            TextView h = text(act, title, 14.5f, TXT, true);
            h.setPadding(0, 0, 0, 10 * dp);
            c.addView(h);
        }
        return c;
    }

    private static LinearLayout row(Activity act, int dp) {
        LinearLayout r = new LinearLayout(act);
        r.setOrientation(LinearLayout.HORIZONTAL);
        r.setGravity(Gravity.CENTER_VERTICAL);
        r.setPadding(0, 6 * dp, 0, 6 * dp);
        return r;
    }

    private static LinearLayout col(Activity act) {
        LinearLayout c = new LinearLayout(act);
        c.setOrientation(LinearLayout.VERTICAL);
        return c;
    }

    private static LinearLayout.LayoutParams weight1() {
        return new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
    }

    private static TextView text(Activity act, String s, float sp, int col, boolean bold) {
        TextView t = new TextView(act);
        t.setText(I18n.tr(s));
        t.setTextSize(sp);
        t.setTextColor(col);
        if (bold) t.getPaint().setFakeBoldText(true);
        t.setDefaultFocusHighlightEnabled(false);
        return t;
    }

    private static GradientDrawable pill(int fill, int stroke, int rad) {
        return VoimaStyle.pill(fill, stroke, 2, rad);
    }
}
