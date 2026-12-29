package dev.thortuner.rs;

import android.content.Context;
import android.graphics.BlendMode;
import android.graphics.BlendModeColorFilter;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.media.AudioManager;
import android.text.TextUtils;
import android.view.Gravity;
import android.view.HapticFeedbackConstants;
import android.view.View;
import android.view.ViewGroup;
import android.widget.HorizontalScrollView;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.SeekBar;
import android.widget.Switch;
import android.widget.TextView;
import java.text.SimpleDateFormat;
import java.util.Date;
import java.util.LinkedHashMap;
import java.util.Locale;
import java.util.Map;
import org.json.JSONArray;
import org.json.JSONObject;

// Full-screen (1240x1080) Display 4 Thor Manager RS dashboard.
// Feature parity with Thor Tuner's bottom manager + AYN Odin stock quick controls.
public final class ThorManagerView extends LinearLayout {
    public interface JsonCb {
        void onResult(JSONObject json);
    }

    public interface Host {
        void onCommand(String cmd);
        void onCommandSilent(String cmd);
        void onHide();
        void onOpenApp();
        void onStandby();
        void onCrosshair(String mode);
        void onFilterPattern(String id);
        void onToggleBlankBot();
        void onToggleBlankTop();
        void onRequestSys();
        void onQueryJson(String cmd, JsonCb cb);
        void onShowGrip();
    }

    private static final int BG = VoimaStyle.BG;
    private static final int CARD = VoimaStyle.CARD;
    private static final int CARD2 = VoimaStyle.CHIP;
    private static final int BORDER = VoimaStyle.HAIRLINE;
    private static final int TXT = VoimaStyle.TXT;
    private static final int MUTED = VoimaStyle.MUTED;
    private static final int WHITE = 0xFFF2F2F5;
    private static final int RED_BG = 0xFF7A1E22;
    private static final int RED_STROKE = 0xFFA63238;
    private static final int GREEN = VoimaStyle.GREEN;

    private int acc() { return ThemeAcc.accent(c); }
    private int onAcc() { return ThemeAcc.onAccent(); }

    private static final String[][] TABS = {
        {"monitor", "Monitor"},
        {"perf", "Performance"},
        {"display", "Display"},
        {"lights", "Lights"},
        {"controls", "Controls"},
        {"audio", "Audio"},
        {"power", "Power"},
        {"apps", "Apps"},
        {"guide", "Guide"},
        {"views", "Views"},
        {"system", "System"}
    };

    private static final String[] SWATCHES = {
        "ff2a1a", "ff8a33", "ffd43b", "34d399", "22c7e6",
        "3f6bff", "9b5cff", "ff5ca8", "ffffff", "ffcc88"
    };

    private static final String[][] FILTERS = {
        {"off", "Off"}, {"vivid", "Vivid"}, {"crt", "CRT"}, {"aperture", "Aperture"}, {"shadow", "Shadow"},
        {"softcrt", "Soft CRT"}, {"scan", "Scanlines"}, {"vhs", "VHS"}, {"lcd", "LCD grid"}, {"dot", "Dot matrix"},
        {"gb", "Game Boy"}, {"pocket", "GB Pocket"}, {"gblight", "GB Light"}, {"gba", "GBA"}, {"nds", "DS"},
        {"psp", "PSP"}, {"film", "Film"}, {"warm", "Warm"}, {"bw", "B&W"}, {"sepia", "Sepia"}
    };

    private final Context c;
    private final Host host;
    private final AudioManager audio;
    private final int dp;

    private String curTab = "quick";
    private int quickPage = 0;
    private int quickPages = 2;
    private String lastTheme = "";
    private String builtPerfStyle = "thor";
    private String builtEngineMode = "thor";
    private String crosshairMode = "off";
    private boolean joinBri = false;
    private boolean topBlanked = false;
    private boolean botBlanked = false;
    private JSONObject lastSt;
    private JSONObject lastSys;
    private JSONArray lastLogs;

    // Top status strip, Media Island pill, advanced tabs, bottom dock
    private View tabBarWrap, mediaPill;
    private TextView tvClock, tvGameChip, btnCloseGame, tvStatusWifi, tvStatusBat, tvMediaTitle, btnMediaPlay, btnAynChip;
    private boolean lastAynMode = false;
    private final Date tmpDate = new Date();
    private int lastMonBtnMask = -1;
    private int lastFanAutoState = -1;
    private int lastClipRecState = -1;
    private String lastSwatchHex = "";
    private final Map<String, Integer> sysTileState = new LinkedHashMap<>();
    private final Map<String, TextView> tabBtns = new LinkedHashMap<>();
    private final Map<String, OdinWidgets.IconBadge> dockIcons = new LinkedHashMap<>();
    private final Map<String, TextView> dockLabels = new LinkedHashMap<>();
    private LinearLayout bodyBox;
    private ScrollView bodyScroll;

    // Bento Home (Panel) live refs + tile customizer state (#22)
    // Pure Thor Tuner RS defaults first; AYN Stock toggles (focus, direct_pwr, vib) hidden unless AYN toggle is ON.
    private static final String DEFAULT_PANEL_ORDER =
            "perf,fan,ram,led,hz,blk_bot,blk_top,shot,wifi,bt,clip,dsp,pad,xhair,night,standby,focus,direct_pwr,vib";
    private static final String[][] TILE_DEFS = {
        {"perf", "perf", "Performance"},
        {"fan", "fan", "Fan"},
        {"ram", "ram", "Clean RAM"},
        {"led", "led", "Stick LED"},
        {"hz", "hz", "Auto Hz"},
        {"blk_bot", "blk_bot", "Blank Bottom"},
        {"blk_top", "blk_top", "Blank Top"},
        {"shot", "shot", "Screenshot"},
        {"wifi", "wifi", "Wi-Fi"},
        {"bt", "bt", "Bluetooth"},
        {"clip", "clip", "Record Clip"},
        {"dsp", "dsp", "Audio DSP"},
        {"pad", "pad", "ABXY"},
        {"xhair", "xhair", "Crosshair"},
        {"night", "night", "Dark Mode"},
        {"standby", "standby", "Standby"},
        {"focus", "focus", "Auto-lock"},
        {"direct_pwr", "direct_pwr", "Direct Power"},
        {"vib", "vib", "Vibration"}
    };

    private static boolean isAynOnlyTile(String id) {
        return "focus".equals(id) || "direct_pwr".equals(id) || "vib".equals(id);
    }

    private boolean isAynOn() {
        return lastSt != null
                && lastSt.optJSONObject("cfg") != null
                && "ayn".equals(lastSt.optJSONObject("cfg").optString("engine_mode", "thor"));
    }
    private final SimpleDateFormat fmtClock = new SimpleDateFormat("HH:mm", Locale.getDefault());
    private TextView tvHeroPill, tvHeroFps, tvHeroFt, tvBentoTemp, tvBentoFan;
    private GaugeView.SparkView heroSpark;
    private int lastHeroHz = -1;
    private int lastHeroAcc = 0;
    private String lastTileCfgSig = "";
    private boolean editingTiles = false;
    private final java.util.List<String> editOrder = new java.util.ArrayList<>();
    private final java.util.Set<String> editHidden = new java.util.HashSet<>();
    private OdinWidgets.MiniRing ringCpu, ringGpu, ringPwr, ringRam;
    private final Map<String, OdinWidgets.IconBadge> bentoIcons = new LinkedHashMap<>();
    private final Map<String, TextView> bentoLabels = new LinkedHashMap<>();
    private View dotP0, dotP1, dotP2;
    private LinearLayout bentoGridWrap;

    // Tab-local live refs (cleared on tab rebuild)
    private GaugeView gFps, gTemp, gRam;
    private TextView subFps, subTemp, subRam, tvSparkHdr, tvLogs;
    private GaugeView.SparkView spark;
    private final TextView[] clkMhz = new TextView[4];
    private final TextView[] clkSub = new TextView[4];
    private TextView btnPause, btnReplay, btnShotBoth;

    private GaugeView.LedPreviewView ledPrev;
    private TextView tvLedInfo, btnCustomCol;
    private ColorPickerView customPicker;
    private boolean showCustomPicker = false;
    private final Map<String, View> swatchViews = new LinkedHashMap<>();

    private SeekBar sbBriTop, sbBriBot, sbLedBri, sbFan, sbVol, sbSat, sbPower;
    private TextView lblBriTop, lblBriBot, lblLedBri, lblFan, lblVol, lblSat, lblPower, btnJoinBri, btnFanAuto;
    private boolean dragBriTop, dragBriBot, dragLedBri, dragFan, dragVol, dragSat, dragPower;
    private long lastDragMs = 0L;

    private final Map<String, Switch> switches = new LinkedHashMap<>();
    private final Map<String, Map<String, TextView>> segGroups = new LinkedHashMap<>();
    private final Map<String, String> segSelected = new LinkedHashMap<>();
    private final Map<String, TextView> sysTiles = new LinkedHashMap<>();
    private boolean applyingUi = false;

    public ThorManagerView(Context ctx, Host host, String initialCrosshair) {
        super(ctx);
        this.c = ctx;
        this.host = host;
        this.crosshairMode = initialCrosshair != null ? initialCrosshair : "off";
        this.lastTheme = ThemeAcc.name();
        this.audio = (AudioManager) ctx.getSystemService(Context.AUDIO_SERVICE);
        this.dp = Math.max(1, Math.round(ctx.getResources().getDisplayMetrics().density));

        setOrientation(VERTICAL);
        setBackgroundColor(BG);
        setPadding(10 * dp, 8 * dp, 10 * dp, 8 * dp);

        buildHeader();
        buildTabBar();

        bodyScroll = new ScrollView(c);
        bodyScroll.setFillViewport(true);
        bodyScroll.setVerticalScrollBarEnabled(false);
        bodyBox = new LinearLayout(c);
        bodyBox.setOrientation(VERTICAL);
        bodyScroll.addView(bodyBox, new ViewGroup.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        LinearLayout.LayoutParams slp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f);
        slp.topMargin = 6 * dp;
        slp.bottomMargin = 6 * dp;
        addView(bodyScroll, slp);

        buildDock();
        selectTab("quick");
    }

    public void setBlankState(boolean topBlk, boolean botBlk) {
        this.topBlanked = topBlk;
        this.botBlanked = botBlk;
        updateBlankButtons();
    }

    public String getCurrentTab() {
        return curTab;
    }

    public int getQuickPage() {
        return quickPage;
    }

    public void setQuickPage(int page) {
        this.quickPage = Math.max(0, page);
        if ("quick".equals(curTab)) {
            populateBentoGrid();
            if (lastSt != null) applyBento(lastSt, optCfg());
        }
    }

    public void updateSys(JSONObject sys) {
        this.lastSys = sys;
        if (lastSt != null) update(lastSt, lastLogs);
    }

    public void update(JSONObject st, JSONArray logs) {
        if (st == null) return;
        this.lastSt = st;
        if (logs != null) this.lastLogs = logs;

        String th = st.optString("theme", "");
        if (!th.isEmpty() && !th.equals(lastTheme)) {
            boolean wasEmpty = lastTheme.isEmpty();
            lastTheme = th;
            ThemeAcc.set(c, th);
            if (!wasEmpty) {
                selectTab(curTab);
                return;
            }
        }

        applyingUi = true;
        try {
            // Top slim status bar (like AYN Thor stock: clock left, Wi-Fi + battery right)
            tmpDate.setTime(System.currentTimeMillis());
            VoimaStyle.setTextIfChanged(tvClock, fmtClock.format(tmpDate));
            String xh = st.optString("crosshair", "");
            if (!xh.isEmpty()) crosshairMode = xh;
            String game = st.optString("game", "");
            String pkg = st.optString("pkg", "");
            boolean hasGame = !pkg.isEmpty();
            if (hasGame) {
                String gLabel = game.isEmpty() ? pkg : game;
                if (gLabel.length() > 18) gLabel = gLabel.substring(0, 17) + "…";
                VoimaStyle.setTextIfChanged(tvGameChip, gLabel);
                if (tvGameChip.getVisibility() != VISIBLE) tvGameChip.setVisibility(VISIBLE);
                if (btnCloseGame.getVisibility() != VISIBLE) btnCloseGame.setVisibility(VISIBLE);
            } else {
                if (tvGameChip.getVisibility() != GONE) tvGameChip.setVisibility(GONE);
                if (btnCloseGame.getVisibility() != GONE) btnCloseGame.setVisibility(GONE);
            }
            boolean wifi = st.optBoolean("wifi_on", false);
            double kbps = st.optDouble("net_kbps", 0.0);
            String netStr = kbps >= 1024.0
                    ? String.format(Locale.US, "%.1fMB/S", kbps / 1024.0)
                    : String.format(Locale.US, "%.1fKB/S", kbps);
            VoimaStyle.setTextIfChanged(tvStatusWifi, wifi ? (netStr + " · Wi-Fi") : I18n.tr("Wi-Fi Off"));
            VoimaStyle.setTextColorIfChanged(tvStatusWifi, wifi ? TXT : MUTED);
            boolean chg = st.optBoolean("bat_chg", false);
            VoimaStyle.setTextIfChanged(tvStatusBat, (chg ? "⚡ " : "") + st.optInt("bat_pct", 0) + "%");
            boolean aynNow = st.optJSONObject("cfg") != null
                    && "ayn".equals(st.optJSONObject("cfg").optString("engine_mode", "thor"));
            if (btnAynChip != null && aynNow != lastAynMode) {
                lastAynMode = aynNow;
                int a = acc();
                btnAynChip.setBackground(VoimaStyle.card(aynNow ? VoimaStyle.tintBg(VoimaStyle.CARD, a, 0.28f) : VoimaStyle.CHIP, 999 * dp));
                btnAynChip.setTextColor(aynNow ? a : MUTED);
                if ("quick".equals(curTab) && !editingTiles) populateBentoGrid();
                else if ("lights".equals(curTab)) { selectTab("lights"); return; }
            }
            updateMediaPill();

            JSONObject cfg = st.optJSONObject("cfg");
            if (cfg == null) cfg = new JSONObject();

            if ("quick".equals(curTab)) applyBento(st, cfg);
            else if ("brightness".equals(curTab)) applyBrightness(st);
            else if ("monitor".equals(curTab)) applyMonitor(st, lastLogs);
            else if ("perf".equals(curTab)) applyPerf(st, cfg);
            else if ("display".equals(curTab)) applyDisplay(st, cfg);
            else if ("lights".equals(curTab)) applyLights(st, cfg);
            else if ("controls".equals(curTab)) applyControls(st, cfg);
            else if ("audio".equals(curTab)) applyAudio(st, cfg);
            else if ("power".equals(curTab)) applyPower(st, cfg);
            else if ("system".equals(curTab)) applySystem(st);
        } finally {
            applyingUi = false;
        }
    }

    // ─── Slim Top Status Strip, Advanced Tabs, Bottom Icon Dock ───────────────

    private void buildHeader() {
        LinearLayout row = new LinearLayout(c);
        row.setOrientation(HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setPadding(6 * dp, 0, 6 * dp, 2 * dp);

        tvClock = tv(fmtClock.format(new Date()), 13.5f, TXT, true);
        row.addView(tvClock);

        tvGameChip = tv("", 11.5f, MUTED, true);
        tvGameChip.setPadding(10 * dp, 0, 6 * dp, 0);
        tvGameChip.setSingleLine(true);
        tvGameChip.setEllipsize(TextUtils.TruncateAt.END);
        tvGameChip.setVisibility(GONE);
        row.addView(tvGameChip);

        btnCloseGame = pillBtn(I18n.tr("Close"), RED_BG, 0xFFFFE4E4, RED_STROKE, v -> host.onCommand("CLOSE_GAME"));
        btnCloseGame.setTextSize(10.5f);
        btnCloseGame.setPadding(8 * dp, 3 * dp, 8 * dp, 3 * dp);
        btnCloseGame.setVisibility(GONE);
        row.addView(btnCloseGame);

        row.addView(new View(c), new LinearLayout.LayoutParams(0, 1, 1f));

        // Tiny always-visible AYN toggle pill (OFF by default; enables AYN stock quick settings when ON)
        btnAynChip = tv("● AYN", 10.5f, MUTED, true);
        btnAynChip.setPadding(9 * dp, 3 * dp, 9 * dp, 3 * dp);
        btnAynChip.setBackground(VoimaStyle.card(VoimaStyle.CHIP, 999 * dp));
        btnAynChip.setOnClickListener(v -> {
            v.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP);
            boolean nextAyn = !isAynOn();
            String nextMode = nextAyn ? "ayn" : "thor";
            putOptCfg("engine_mode", nextMode);
            putOptSt("perf_mode", nextAyn ? "standard" : "auto");
            putOptSt("fan_manual", -1);
            lastAynMode = nextAyn;
            int a = acc();
            btnAynChip.setBackground(VoimaStyle.card(nextAyn ? VoimaStyle.tintBg(VoimaStyle.CARD, a, 0.28f) : VoimaStyle.CHIP, 999 * dp));
            btnAynChip.setTextColor(nextAyn ? a : MUTED);
            if ("quick".equals(curTab) && !editingTiles) {
                populateBentoGrid();
                if (lastSt != null) applyBento(lastSt, optCfg());
            } else if ("lights".equals(curTab) || "perf".equals(curTab)) {
                selectTab(curTab);
            }
            host.onCommand("SET_ENGINE_PRESET " + nextMode);
        });
        LinearLayout.LayoutParams ayLp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        ayLp.rightMargin = 10 * dp;
        row.addView(btnAynChip, ayLp);

        tvStatusWifi = tv("Wi-Fi", 12, TXT, true);
        LinearLayout.LayoutParams wlp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        wlp.rightMargin = 12 * dp;
        row.addView(tvStatusWifi, wlp);

        tvStatusBat = tv("100%", 12.5f, TXT, true);
        tvStatusBat.setBackground(pill(0xFF14141C, BORDER, 6 * dp));
        tvStatusBat.setPadding(8 * dp, 2 * dp, 8 * dp, 2 * dp);
        row.addView(tvStatusBat);

        addView(row);

        // #21 Media Island pill (hidden automatically when no active MediaSession)
        LinearLayout mp = new LinearLayout(c);
        mp.setOrientation(HORIZONTAL);
        mp.setGravity(Gravity.CENTER_VERTICAL);
        mp.setBackground(pill(0xFF111118, 0xFF262634, 14 * dp));
        mp.setPadding(10 * dp, 4 * dp, 8 * dp, 4 * dp);
        mp.setVisibility(GONE);
        tvMediaTitle = tv("", 11, TXT, true);
        tvMediaTitle.setSingleLine(true);
        tvMediaTitle.setEllipsize(TextUtils.TruncateAt.END);
        mp.addView(tvMediaTitle, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
        TextView bPrev = tv("⏮", 13, MUTED, true);
        bPrev.setPadding(8 * dp, 2 * dp, 8 * dp, 2 * dp);
        bPrev.setOnClickListener(v -> { MediaService.prev(); updateMediaPill(); });
        btnMediaPlay = tv("⏯", 13, WHITE, true);
        btnMediaPlay.setPadding(8 * dp, 2 * dp, 8 * dp, 2 * dp);
        btnMediaPlay.setOnClickListener(v -> { MediaService.playPause(); postDelayed(this::updateMediaPill, 200); });
        TextView bNext = tv("⏭", 13, MUTED, true);
        bNext.setPadding(8 * dp, 2 * dp, 6 * dp, 2 * dp);
        bNext.setOnClickListener(v -> { MediaService.next(); updateMediaPill(); });
        mp.addView(bPrev);
        mp.addView(btnMediaPlay);
        mp.addView(bNext);
        LinearLayout.LayoutParams mplp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        mplp.topMargin = 4 * dp;
        mediaPill = mp;
        addView(mp, mplp);
    }

    private void updateMediaPill() {
        if (mediaPill == null) return;
        MediaService.Snapshot sn = MediaService.latest;
        if (sn != null && sn.active && !sn.title.isEmpty()) {
            String txt = sn.artist.isEmpty() ? ("♪ " + sn.title) : ("♪ " + sn.title + " · " + sn.artist);
            tvMediaTitle.setText(txt);
            btnMediaPlay.setText(sn.playing ? "⏸" : "▶");
            mediaPill.setVisibility(VISIBLE);
        } else {
            mediaPill.setVisibility(GONE);
        }
    }

    private JSONObject optCfg() {
        if (lastSt == null) lastSt = new JSONObject();
        JSONObject cfg = lastSt.optJSONObject("cfg");
        if (cfg == null) {
            cfg = new JSONObject();
            try { lastSt.put("cfg", cfg); } catch (Throwable ignored) { }
        }
        return cfg;
    }

    private void putOptSt(String key, Object val) {
        if (lastSt == null) lastSt = new JSONObject();
        try { lastSt.put(key, val); } catch (Throwable ignored) { }
    }

    private void putOptCfg(String key, String val) {
        try { optCfg().put(key, val); } catch (Throwable ignored) { }
    }

    private void putOptSys(String key, String val) {
        if (lastSys == null) lastSys = new JSONObject();
        try { lastSys.put(key, val); } catch (Throwable ignored) { }
    }

    private void buildTabBar() {
        HorizontalScrollView hsv = new HorizontalScrollView(c);
        hsv.setHorizontalScrollBarEnabled(false);
        LinearLayout strip = new LinearLayout(c);
        strip.setOrientation(HORIZONTAL);
        for (int i = 0; i < TABS.length; i++) {
            final String id = TABS[i][0];
            TextView b = tv(I18n.tr(TABS[i][1]), 11.5f, MUTED, true);
            b.setGravity(Gravity.CENTER);
            b.setPadding(8 * dp, 6 * dp, 8 * dp, 6 * dp);
            b.setOnClickListener(v -> {
                v.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP);
                selectTab(id);
            });
            LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
            if (i > 0) lp.leftMargin = 4 * dp;
            strip.addView(b, lp);
            tabBtns.put(id, b);
        }
        hsv.addView(strip);
        LinearLayout.LayoutParams hlp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        hlp.topMargin = 6 * dp;
        tabBarWrap = hsv;
        addView(hsv, hlp);
    }

    private void buildDock() {
        // Voimathor floating rounded dock card (panel-styles.png)
        LinearLayout dock = new LinearLayout(c);
        dock.setOrientation(HORIZONTAL);
        dock.setGravity(Gravity.CENTER_VERTICAL);
        dock.setBackground(VoimaStyle.card(CARD, 24 * dp));
        dock.setPadding(8 * dp, 8 * dp, 8 * dp, 6 * dp);

        String[][] items = {
            {"quick", "dock_home", "Panel"},
            {"brightness", "dock_bri", "Quick"},
            {"adv", "dock_adv", "Settings"},
            {"app", "dock_app", "App"},
            {"hide", "dock_hide", "Hide"}
        };
        for (String[] it : items) {
            final String did = it[0];
            LinearLayout col = new LinearLayout(c);
            col.setOrientation(VERTICAL);
            col.setGravity(Gravity.CENTER_HORIZONTAL);
            OdinWidgets.IconBadge ic = new OdinWidgets.IconBadge(c, it[1], false);
            col.addView(ic, new LinearLayout.LayoutParams(42 * dp, 42 * dp));
            TextView lbl = tv(I18n.tr(it[2]), 10.5f, MUTED, true);
            lbl.setGravity(Gravity.CENTER);
            LinearLayout.LayoutParams llp = new LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
            llp.topMargin = 3 * dp;
            col.addView(lbl, llp);
            col.setOnClickListener(v -> {
                v.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP);
                if ("app".equals(did)) host.onOpenApp();
                else if ("hide".equals(did)) host.onHide();
                else if ("adv".equals(did)) selectTab("quick".equals(curTab) || "brightness".equals(curTab) ? "monitor" : curTab);
                else selectTab(did);
            });
            VoimaStyle.attachPressScale(col);
            dock.addView(col, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
            dockIcons.put(did, ic);
            dockLabels.put(did, lbl);
        }
        addView(dock);
    }

    public void selectTab(String id) {
        boolean isAdv = !"quick".equals(id) && !"brightness".equals(id);
        if (tabBarWrap != null) tabBarWrap.setVisibility(isAdv ? VISIBLE : GONE);
        curTab = id;

        String dockActive = "quick".equals(id) ? "quick" : ("brightness".equals(id) ? "brightness" : "adv");
        for (Map.Entry<String, OdinWidgets.IconBadge> e : dockIcons.entrySet()) {
            boolean on = e.getKey().equals(dockActive);
            e.getValue().setState(on, acc());
            TextView l = dockLabels.get(e.getKey());
            if (l != null) l.setTextColor(on ? TXT : MUTED);
        }

        for (Map.Entry<String, TextView> e : tabBtns.entrySet()) {
            boolean on = e.getKey().equals(id);
            TextView b = e.getValue();
            b.setBackground(pill(on ? WHITE : CARD2, on ? WHITE : BORDER, 16 * dp));
            b.setTextColor(on ? 0xFF000000 : MUTED);
        }

        switches.clear();
        segGroups.clear();
        segSelected.clear();
        sysTiles.clear();
        sysTileState.clear();
        bentoIcons.clear();
        bentoLabels.clear();
        swatchViews.clear();
        lastMonBtnMask = -1;
        lastFanAutoState = -1;
        lastClipRecState = -1;
        lastSwatchHex = "";
        gFps = gTemp = gRam = null;
        ringCpu = ringGpu = ringPwr = ringRam = null;
        tvHeroPill = tvHeroFps = tvBentoTemp = tvBentoFan = null;
        lastHeroHz = -1;
        spark = null;
        ledPrev = null;
        customPicker = null;
        btnPause = btnReplay = btnShotBoth = null;
        sbBriTop = sbBriBot = sbLedBri = sbFan = sbVol = sbSat = sbPower = null;
        bodyBox.removeAllViews();
        bodyScroll.scrollTo(0, 0);

        switch (id) {
            case "quick": buildBento(); if (lastSys == null) host.onRequestSys(); break;
            case "brightness": buildBrightness(); break;
            case "monitor": buildMonitor(); break;
            case "perf": buildPerf(); break;
            case "display": buildDisplay(); host.onRequestSys(); break;
            case "lights": buildLights(); break;
            case "controls": buildControls(); break;
            case "audio": buildAudio(); host.onRequestSys(); break;
            case "power": buildPower(); break;
            case "apps": buildApps(); break;
            case "guide": buildGuide(); break;
            case "views": buildViews(); break;
            case "system": buildSystem(); host.onRequestSys(); break;
        }
        updateBlankButtons();
        if (lastSt != null) update(lastSt, lastLogs);
    }

    // ─── PANEL: AYN THOR STOCK BENTO DASHBOARD ────────────────────────────────

    private void buildBento() {
        // Top Bento Row (Left 36%: Hero FPS Card | Right 64%: 4x2 Circular Icon Grid w/ 2 pages)
        LinearLayout topRow = new LinearLayout(c);
        topRow.setOrientation(HORIZONTAL);

        // Left: Hero FPS Card (Voimathor solid accent pill + huge FPS + mini frame-time sparkline)
        LinearLayout fpsCard = bentoCard();
        fpsCard.setGravity(Gravity.CENTER_HORIZONTAL);
        fpsCard.setPadding(12 * dp, 14 * dp, 12 * dp, 10 * dp);

        tvHeroPill = tv(I18n.tr("120 Hz mode"), 12, onAcc(), true);
        tvHeroPill.setGravity(Gravity.CENTER);
        tvHeroPill.setPadding(14 * dp, 6 * dp, 14 * dp, 6 * dp);
        tvHeroPill.setBackground(VoimaStyle.card(acc(), 999 * dp));
        tvHeroPill.setOnClickListener(v -> {
            v.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP);
            int cur = lastSt != null ? lastSt.optInt("hz", 120) : 120;
            int next = cur <= 60 ? 120 : 60;
            putOptSt("hz", next);
            putOptSt("fps_cap", next);
            putOptCfg("gov_hz", "0");
            applyBento(lastSt, optCfg());
            host.onCommand("SET_FPS_CAP " + next);
        });
        fpsCard.addView(tvHeroPill, new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT));

        fpsCard.addView(new View(c), new LinearLayout.LayoutParams(1, 0, 1f));

        LinearLayout numRow = new LinearLayout(c);
        numRow.setOrientation(HORIZONTAL);
        numRow.setGravity(Gravity.CENTER_HORIZONTAL | Gravity.BOTTOM);
        tvHeroFps = tv("--", 52, WHITE, true);
        TextView tvHeroUnit = tv(" FPS", 14, VoimaStyle.SUB, true);
        tvHeroUnit.setPadding(2 * dp, 0, 0, 9 * dp);
        numRow.addView(tvHeroFps);
        numRow.addView(tvHeroUnit);
        fpsCard.addView(numRow);

        fpsCard.addView(new View(c), new LinearLayout.LayoutParams(1, 0, 0.7f));

        heroSpark = new GaugeView.SparkView(c, 0f, 130f, acc());
        LinearLayout.LayoutParams spLp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 30 * dp);
        spLp.bottomMargin = 4 * dp;
        fpsCard.addView(heroSpark, spLp);

        tvHeroFt = tv("-- ms", 11, MUTED, true);
        tvHeroFt.setGravity(Gravity.CENTER);
        fpsCard.addView(tvHeroFt);

        LinearLayout.LayoutParams flp = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.MATCH_PARENT, 0.36f);
        flp.rightMargin = 8 * dp;
        topRow.addView(fpsCard, flp);

        // Right: Horizontally Swipeable 4x2 Circular Icon Grid (2 slides + tappable dots)
        LinearLayout gridCard = new LinearLayout(c) {
            private float sx, sy;

            @Override
            public boolean onInterceptTouchEvent(android.view.MotionEvent ev) {
                switch (ev.getActionMasked()) {
                    case android.view.MotionEvent.ACTION_DOWN:
                        sx = ev.getX();
                        sy = ev.getY();
                        break;
                    case android.view.MotionEvent.ACTION_MOVE: {
                        float dx = ev.getX() - sx;
                        float dy = ev.getY() - sy;
                        if (Math.abs(dx) > 22 * dp && Math.abs(dx) > Math.abs(dy) * 1.2f) {
                            getParent().requestDisallowInterceptTouchEvent(true);
                            return true;
                        }
                        break;
                    }
                }
                return false;
            }

            @Override
            public boolean onTouchEvent(android.view.MotionEvent ev) {
                switch (ev.getActionMasked()) {
                    case android.view.MotionEvent.ACTION_DOWN:
                        sx = ev.getX();
                        sy = ev.getY();
                        return true;
                    case android.view.MotionEvent.ACTION_MOVE: {
                        float dx = ev.getX() - sx;
                        if (bentoGridWrap != null) {
                            bentoGridWrap.setTranslationX(dx * 0.28f);
                        }
                        return true;
                    }
                    case android.view.MotionEvent.ACTION_UP:
                    case android.view.MotionEvent.ACTION_CANCEL: {
                        float dx = ev.getX() - sx;
                        if (bentoGridWrap != null) {
                            bentoGridWrap.animate().translationX(0f).setDuration(140).start();
                        }
                        if (Math.abs(dx) > 32 * dp) {
                            int next = dx < 0 ? Math.min(quickPages - 1, quickPage + 1) : Math.max(0, quickPage - 1);
                            if (next != quickPage) {
                                performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP);
                                switchQuickPage(next, dx < 0 ? 1 : -1);
                            }
                        }
                        return true;
                    }
                }
                return super.onTouchEvent(ev);
            }
        };
        gridCard.setOrientation(VERTICAL);
        gridCard.setBackground(VoimaStyle.card(CARD, 24 * dp));
        gridCard.setPadding(10 * dp, 12 * dp, 10 * dp, 6 * dp);

        bentoGridWrap = new LinearLayout(c);
        bentoGridWrap.setOrientation(VERTICAL);
        bentoGridWrap.setGravity(Gravity.CENTER_VERTICAL);
        gridCard.addView(bentoGridWrap, new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f));

        // 2-dot page switcher + inline Bento Tile Customizer button (#22)
        LinearLayout dotsRow = new LinearLayout(c);
        dotsRow.setOrientation(HORIZONTAL);
        dotsRow.setGravity(Gravity.CENTER_VERTICAL);
        dotsRow.setPadding(6 * dp, 2 * dp, 6 * dp, 2 * dp);
        dotsRow.addView(new View(c), new LinearLayout.LayoutParams(24 * dp, 1));
        LinearLayout dots = new LinearLayout(c);
        dots.setOrientation(HORIZONTAL);
        dots.setGravity(Gravity.CENTER);
        dots.setPadding(24 * dp, 6 * dp, 24 * dp, 4 * dp);
        dotP0 = new View(c);
        dotP1 = new View(c);
        dotP2 = new View(c);
        LinearLayout.LayoutParams d0lp = new LinearLayout.LayoutParams(8 * dp, 8 * dp);
        d0lp.rightMargin = 10 * dp;
        LinearLayout.LayoutParams d1lp = new LinearLayout.LayoutParams(8 * dp, 8 * dp);
        d1lp.rightMargin = 10 * dp;
        dots.addView(dotP0, d0lp);
        dots.addView(dotP1, d1lp);
        dots.addView(dotP2, new LinearLayout.LayoutParams(8 * dp, 8 * dp));
        dotP2.setVisibility(GONE);
        dots.setOnClickListener(v -> {
            if (editingTiles || quickPages <= 1) return;
            v.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP);
            int next = (quickPage + 1) % quickPages;
            switchQuickPage(next, next > quickPage ? 1 : -1);
        });
        dotsRow.addView(dots, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
        TextView btnEdit = tv("✎", 12, editingTiles ? acc() : MUTED, true);
        btnEdit.setGravity(Gravity.CENTER);
        btnEdit.setPadding(6 * dp, 2 * dp, 6 * dp, 2 * dp);
        btnEdit.setOnClickListener(v -> {
            v.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP);
            editingTiles = !editingTiles;
            btnEdit.setTextColor(editingTiles ? acc() : MUTED);
            if (editingTiles) loadEditTileState();
            populateBentoGrid();
            if (!editingTiles && lastSt != null) {
                applyBento(lastSt, optCfg());
            }
        });
        dotsRow.addView(btnEdit, new LinearLayout.LayoutParams(28 * dp, ViewGroup.LayoutParams.WRAP_CONTENT));
        gridCard.addView(dotsRow);

        topRow.addView(gridCard, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.MATCH_PARENT, 0.64f));
        bodyBox.addView(topRow, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1.65f));

        // Middle Telemetry Row (Left 36%: TEMP + FAN | Right 64%: 4 Color-Coded Mini Rings)
        LinearLayout midRow = new LinearLayout(c);
        midRow.setOrientation(HORIZONTAL);
        LinearLayout.LayoutParams mrp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 0.95f);
        mrp.topMargin = 8 * dp;

        // Left: TWO separate soft mini cards (TEMP + FAN, matching panel-styles.png)
        LinearLayout tfCard = new LinearLayout(c);
        tfCard.setOrientation(HORIZONTAL);
        tfCard.setGravity(Gravity.CENTER_VERTICAL);

        LinearLayout tCol = new LinearLayout(c);
        tCol.setOrientation(VERTICAL);
        tCol.setGravity(Gravity.CENTER_VERTICAL);
        tCol.setBackground(VoimaStyle.card(CARD, 20 * dp));
        tCol.setPadding(12 * dp, 10 * dp, 10 * dp, 10 * dp);
        LinearLayout tHdr = new LinearLayout(c);
        tHdr.setOrientation(HORIZONTAL);
        tHdr.setGravity(Gravity.CENTER_VERTICAL);
        tHdr.addView(new OdinWidgets.IconBadge(c, "temp_sm", true), new LinearLayout.LayoutParams(15 * dp, 15 * dp));
        tHdr.addView(tv(" " + I18n.tr("TEMP"), 10, MUTED, true));
        tCol.addView(tHdr);
        tvBentoTemp = tv("--°C", 19, WHITE, true);
        tvBentoTemp.setPadding(2 * dp, 6 * dp, 0, 0);
        tCol.addView(tvBentoTemp);
        tCol.setOnClickListener(v -> {
            v.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP);
            selectTab("monitor");
        });
        VoimaStyle.attachPressScale(tCol);
        LinearLayout.LayoutParams tBoxLp = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.MATCH_PARENT, 1f);
        tBoxLp.rightMargin = 6 * dp;
        tfCard.addView(tCol, tBoxLp);

        LinearLayout fCol = new LinearLayout(c);
        fCol.setOrientation(VERTICAL);
        fCol.setGravity(Gravity.CENTER_VERTICAL);
        fCol.setBackground(VoimaStyle.card(CARD, 20 * dp));
        fCol.setPadding(12 * dp, 10 * dp, 10 * dp, 10 * dp);
        LinearLayout fHdr = new LinearLayout(c);
        fHdr.setOrientation(HORIZONTAL);
        fHdr.setGravity(Gravity.CENTER_VERTICAL);
        fHdr.addView(new OdinWidgets.IconBadge(c, "fan", true), new LinearLayout.LayoutParams(15 * dp, 15 * dp));
        fHdr.addView(tv(" " + I18n.tr("FAN"), 10, MUTED, true));
        fCol.addView(fHdr);
        tvBentoFan = tv("--%", 19, WHITE, true);
        tvBentoFan.setPadding(2 * dp, 6 * dp, 0, 0);
        fCol.addView(tvBentoFan);
        fCol.setOnClickListener(v -> {
            v.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP);
            selectTab("power");
        });
        VoimaStyle.attachPressScale(fCol);
        tfCard.addView(fCol, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.MATCH_PARENT, 1f));

        LinearLayout.LayoutParams tflp = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.MATCH_PARENT, 0.36f);
        tflp.rightMargin = 8 * dp;
        midRow.addView(tfCard, tflp);

        // Right: 4 Color-Coded Mini Telemetry Rings (CPU pink, GPU cyan, PWR amber, RAM green)
        LinearLayout ringCard = bentoCard();
        ringCard.setOrientation(HORIZONTAL);
        ringCard.setGravity(Gravity.CENTER_VERTICAL);
        ringCard.setPadding(8 * dp, 8 * dp, 8 * dp, 8 * dp);
        ringCard.setOnClickListener(v -> {
            v.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP);
            selectTab("monitor");
        });
        VoimaStyle.attachPressScale(ringCard);

        ringCpu = new OdinWidgets.MiniRing(c, "CPU", "GHz", VoimaStyle.PURPLE);
        ringGpu = new OdinWidgets.MiniRing(c, "GPU", "MHz", VoimaStyle.CYAN);
        ringPwr = new OdinWidgets.MiniRing(c, "PWR", "W",   VoimaStyle.ORANGE);
        ringRam = new OdinWidgets.MiniRing(c, "RAM", "GB",  VoimaStyle.GREEN);
        for (View rv : new View[]{ringCpu, ringGpu, ringPwr, ringRam}) {
            ringCard.addView(rv, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.MATCH_PARENT, 1f));
        }

        midRow.addView(ringCard, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.MATCH_PARENT, 0.64f));
        bodyBox.addView(midRow, mrp);

        populateBentoGrid();
    }

    private void switchQuickPage(int next, int dir) {
        quickPage = next;
        populateBentoGrid();
        if (lastSt != null) {
            applyBento(lastSt, lastSt.optJSONObject("cfg") != null ? lastSt.optJSONObject("cfg") : new JSONObject());
        }
        if (bentoGridWrap != null) {
            bentoGridWrap.setTranslationX(dir * 36 * dp);
            bentoGridWrap.setAlpha(0.25f);
            bentoGridWrap.animate().translationX(0f).alpha(1f).setDuration(160).start();
        }
    }

    private String[] findTileDef(String id) {
        for (String[] d : TILE_DEFS) {
            if (d[0].equals(id)) return d;
        }
        return null;
    }

    private void loadEditTileState() {
        editOrder.clear();
        editHidden.clear();
        JSONObject cfg = lastSt != null ? lastSt.optJSONObject("cfg") : null;
        String ord = cfg != null ? cfg.optString("panel_order", DEFAULT_PANEL_ORDER) : DEFAULT_PANEL_ORDER;
        String hid = cfg != null ? cfg.optString("panel_hidden", "") : "";
        for (String s : ord.split(",")) {
            String t = s.trim();
            if (!isAynOn() && isAynOnlyTile(t)) continue;
            if (!t.isEmpty() && findTileDef(t) != null && !editOrder.contains(t)) editOrder.add(t);
        }
        for (String[] d : TILE_DEFS) {
            if (!isAynOn() && isAynOnlyTile(d[0])) continue;
            if (!editOrder.contains(d[0])) editOrder.add(d[0]);
        }
        for (String s : hid.split(",")) {
            String t = s.trim();
            if (!t.isEmpty()) editHidden.add(t);
        }
    }

    private void populateBentoGrid() {
        if (bentoGridWrap == null) return;
        bentoGridWrap.removeAllViews();
        bentoIcons.clear();
        bentoLabels.clear();

        if (editingTiles) {
            ScrollView sv = new ScrollView(c);
            LinearLayout list = new LinearLayout(c);
            list.setOrientation(VERTICAL);
            for (int i = 0; i < editOrder.size(); i++) {
                final int idx = i;
                final String tid = editOrder.get(i);
                String[] def = findTileDef(tid);
                if (def == null) continue;
                boolean vis = !editHidden.contains(tid);
                LinearLayout row = new LinearLayout(c);
                row.setOrientation(HORIZONTAL);
                row.setGravity(Gravity.CENTER_VERTICAL);
                row.setPadding(4 * dp, 2 * dp, 4 * dp, 2 * dp);
                TextView visBtn = tv(vis ? "✓" : "○", 12, vis ? acc() : MUTED, true);
                visBtn.setPadding(6 * dp, 2 * dp, 8 * dp, 2 * dp);
                visBtn.setOnClickListener(v -> {
                    if (editHidden.contains(tid)) editHidden.remove(tid);
                    else if (editHidden.size() < editOrder.size() - 1) editHidden.add(tid);
                    populateBentoGrid();
                });
                TextView lbl = tv(I18n.tr(def[2]), 11, vis ? TXT : MUTED, false);
                TextView up = tv("▲", 11, idx > 0 ? TXT : 0xFF3A3A46, true);
                up.setPadding(8 * dp, 2 * dp, 8 * dp, 2 * dp);
                up.setOnClickListener(v -> {
                    if (idx > 0) {
                        java.util.Collections.swap(editOrder, idx, idx - 1);
                        populateBentoGrid();
                    }
                });
                TextView dn = tv("▼", 11, idx < editOrder.size() - 1 ? TXT : 0xFF3A3A46, true);
                dn.setPadding(6 * dp, 2 * dp, 6 * dp, 2 * dp);
                dn.setOnClickListener(v -> {
                    if (idx < editOrder.size() - 1) {
                        java.util.Collections.swap(editOrder, idx, idx + 1);
                        populateBentoGrid();
                    }
                });
                row.addView(visBtn);
                row.addView(lbl, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
                row.addView(up);
                row.addView(dn);
                list.addView(row);
            }
            LinearLayout bar = new LinearLayout(c);
            bar.setOrientation(HORIZONTAL);
            bar.setPadding(4 * dp, 6 * dp, 4 * dp, 2 * dp);
            TextView bReset = pillBtn(I18n.tr("Reset"), CARD2, MUTED, BORDER, v -> {
                editHidden.clear();
                editOrder.clear();
                for (String s : DEFAULT_PANEL_ORDER.split(",")) {
                    if (!isAynOn() && isAynOnlyTile(s)) continue;
                    editOrder.add(s);
                }
                populateBentoGrid();
            });
            TextView bDone = pillBtn(I18n.tr("Done"), acc(), onAcc(), acc(), v -> {
                String ord = TextUtils.join(",", editOrder);
                String hid = TextUtils.join(",", editHidden);
                putOptCfg("panel_order", ord);
                putOptCfg("panel_hidden", hid);
                lastTileCfgSig = (isAynOn() ? "1|" : "0|") + ord + "|" + hid;
                host.onCommandSilent("SET panel_order " + ord);
                host.onCommandSilent("SET panel_hidden " + hid);
                editingTiles = false;
                populateBentoGrid();
                if (lastSt != null) {
                    applyBento(lastSt, optCfg());
                }
            });
            LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
            rlp.rightMargin = 6 * dp;
            bar.addView(bReset, rlp);
            bar.addView(bDone, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
            sv.addView(list);
            bentoGridWrap.addView(sv, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f));
            bentoGridWrap.addView(bar);
            return;
        }

        JSONObject cfg = lastSt != null ? lastSt.optJSONObject("cfg") : null;
        String ord = cfg != null ? cfg.optString("panel_order", DEFAULT_PANEL_ORDER) : DEFAULT_PANEL_ORDER;
        String hid = cfg != null ? cfg.optString("panel_hidden", "") : "";
        boolean showAyn = isAynOn();
        lastTileCfgSig = (showAyn ? "1|" : "0|") + ord + "|" + hid;
        java.util.Set<String> hidden = new java.util.HashSet<>();
        for (String s : hid.split(",")) {
            String t = s.trim();
            if (!t.isEmpty()) hidden.add(t);
        }
        java.util.List<String[]> visible = new java.util.ArrayList<>();
        java.util.Set<String> seen = new java.util.HashSet<>();
        for (String s : ord.split(",")) {
            String t = s.trim();
            if (!showAyn && isAynOnlyTile(t)) continue;
            String[] d = findTileDef(t);
            if (d != null && seen.add(t) && !hidden.contains(t)) visible.add(d);
        }
        for (String[] d : TILE_DEFS) {
            if (!showAyn && isAynOnlyTile(d[0])) continue;
            if (seen.add(d[0]) && !hidden.contains(d[0])) visible.add(d);
        }
        quickPages = Math.max(1, (visible.size() + 7) / 8);
        if (quickPage >= quickPages) quickPage = quickPages - 1;
        int start = quickPage * 8;

        for (int r = 0; r < 2; r++) {
            LinearLayout row = new LinearLayout(c);
            row.setOrientation(HORIZONTAL);
            row.setGravity(Gravity.CENTER_VERTICAL);
            LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f);
            if (r > 0) rlp.topMargin = 4 * dp;
            for (int col = 0; col < 4; col++) {
                int idx = start + r * 4 + col;
                if (idx >= visible.size()) {
                    row.addView(new View(c), new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.MATCH_PARENT, 1f));
                    continue;
                }
                String[] def = visible.get(idx);
                final String qid = def[0];
                LinearLayout tile = new LinearLayout(c);
                tile.setOrientation(VERTICAL);
                tile.setGravity(Gravity.CENTER);
                OdinWidgets.IconBadge badge = new OdinWidgets.IconBadge(c, def[1], false);
                tile.addView(badge, new LinearLayout.LayoutParams(50 * dp, 50 * dp));
                TextView lbl = tv(I18n.tr(def[2]), 10.5f, 0xFFD6D6E0, false);
                lbl.setGravity(Gravity.CENTER);
                lbl.setMaxLines(2);
                lbl.setEllipsize(TextUtils.TruncateAt.END);
                LinearLayout.LayoutParams llp = new LinearLayout.LayoutParams(
                        ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
                llp.topMargin = 4 * dp;
                tile.addView(lbl, llp);
                tile.setOnClickListener(v -> {
                    v.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP);
                    onBentoTile(qid);
                });
                VoimaStyle.attachPressScale(tile);
                row.addView(tile, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.MATCH_PARENT, 1f));
                bentoIcons.put(qid, badge);
                bentoLabels.put(qid, lbl);
            }
            bentoGridWrap.addView(row, rlp);
        }

        if (dotP0 != null && dotP1 != null && dotP2 != null) {
            dotP0.setBackground(circle(quickPage == 0 ? acc() : 0xFF3A3A46, quickPage == 0 ? acc() : 0xFF3A3A46));
            dotP1.setBackground(circle(quickPage == 1 ? acc() : 0xFF3A3A46, quickPage == 1 ? acc() : 0xFF3A3A46));
            dotP2.setBackground(circle(quickPage == 2 ? acc() : 0xFF3A3A46, quickPage == 2 ? acc() : 0xFF3A3A46));
            dotP1.setVisibility(quickPages > 1 ? VISIBLE : GONE);
            dotP2.setVisibility(quickPages > 2 ? VISIBLE : GONE);
        }
    }

    private void onBentoTile(String id) {
        switch (id) {
            case "focus": {
                int cur = lastSt != null ? lastSt.optInt("focus_lock_mode", lastSt.optBoolean("focus_lock", false) ? 1 : 0) : 0;
                int next = (cur + 1) % 3;
                putOptSt("focus_lock_mode", next);
                putOptSt("focus_lock", next != 0);
                applyBento(lastSt, optCfg());
                host.onCommand("TOGGLE_FOCUS_LOCK");
                break;
            }
            case "hz": {
                int cap = lastSt != null ? lastSt.optInt("fps_cap", 0) : 0;
                int next = ThorCore.LOADED ? ThorCore.nextFpsCap(cap) : (cap == 0 ? 60 : (cap == 60 ? 120 : 0));
                putOptSt("fps_cap", next);
                if (next == 60 || next == 120) putOptSt("hz", next);
                putOptCfg("gov_hz", next == 0 ? "1" : "0");
                applyBento(lastSt, optCfg());
                host.onCommand("SET_FPS_CAP " + next);
                break;
            }
            case "perf": {
                JSONObject pcfg = optCfg();
                String emode = pcfg.optString("engine_mode", "thor");
                String pstyle = pcfg.optString("perf_style", "thor");
                String p = lastSt != null ? lastSt.optString("perf_mode", "auto") : "auto";
                String next = ThorCore.LOADED ? ThorCore.nextPerfMode(emode, pstyle, p) : "auto";
                putOptSt("perf_mode", next);
                applyBento(lastSt, pcfg);
                host.onCommand("SET_PERF " + next);
                break;
            }
            case "fan": {
                int fm = lastSt != null ? lastSt.optInt("fan_manual", -1) : -1;
                JSONObject pcfg = optCfg();
                String f = pcfg.optString("fan_profile", "cool");
                String next = ThorCore.LOADED ? ThorCore.nextFanProfile(fm, f) : "off";
                putOptCfg("fan_profile", next);
                putOptSt("fan_manual", -1);
                applyBento(lastSt, pcfg);
                host.onCommand("SET fan_profile " + next);
                break;
            }
            case "ram": host.onCommand("ACTION ramboost"); break;
            case "pad": {
                int po = lastSt != null ? lastSt.optInt("pad_ovr", -1) : -1;
                String next = po < 0 ? "xbox" : (po == 0 ? "nintendo" : "auto");
                int nextCode = "xbox".equals(next) ? 0 : ("nintendo".equals(next) ? 1 : -1);
                putOptSt("pad_ovr", nextCode);
                applyBento(lastSt, optCfg());
                host.onCommand("SET_PAD " + next);
                break;
            }
            case "direct_pwr": {
                boolean next = !(lastSt != null && lastSt.optBoolean("direct_power", false));
                putOptSt("direct_power", next);
                applyBento(lastSt, optCfg());
                host.onCommand("TOGGLE_DIRECT_PWR");
                break;
            }
            case "vib": {
                boolean next = !(lastSt == null || lastSt.optBoolean("vib_on", true));
                putOptSt("vib_on", next);
                applyBento(lastSt, optCfg());
                host.onCommand("TOGGLE_VIB");
                break;
            }
            case "blk_bot": host.onToggleBlankBot(); break;
            case "blk_top": host.onToggleBlankTop(); break;
            case "led": {
                JSONObject pcfg = optCfg();
                String m = pcfg.optString("led_mode", "ambient");
                String next;
                if (isAynOn()) {
                    next = "ambient".equals(m) ? "static"
                            : ("static".equals(m) ? "system"
                            : ("system".equals(m) ? "off" : "ambient"));
                } else {
                    next = "ambient".equals(m) ? "static"
                            : ("static".equals(m) ? "off" : "ambient");
                }
                putOptCfg("led_mode", next);
                applyBento(lastSt, pcfg);
                host.onCommand("SET led_mode " + next);
                break;
            }
            case "wifi": {
                boolean next = !(lastSt != null && lastSt.optBoolean("wifi_on", false));
                putOptSt("wifi_on", next);
                applyBento(lastSt, optCfg());
                host.onCommand("TOGGLE_RADIO wifi");
                break;
            }
            case "bt": {
                boolean next = !(lastSt != null && lastSt.optBoolean("bt_on", false));
                putOptSt("bt_on", next);
                applyBento(lastSt, optCfg());
                host.onCommand("TOGGLE_RADIO bt");
                break;
            }
            case "shot": host.onCommand("SCREENSHOT"); break;
            case "clip": {
                boolean next = !(lastSt != null && lastSt.optBoolean("recording", false));
                putOptSt("recording", next);
                applyBento(lastSt, optCfg());
                host.onCommand("RECORD_CLIP");
                break;
            }
            case "night": {
                boolean next = !(lastSys != null && "1".equals(lastSys.optString("night", "1")));
                putOptSys("night", next ? "1" : "0");
                styleBentoTile("night", next, I18n.tr("Dark Mode"));
                host.onCommand("SYS_SET night " + (next ? "1" : "0"));
                break;
            }
            case "xhair": {
                crosshairMode = "off".equals(crosshairMode) ? "dot"
                        : ("dot".equals(crosshairMode) ? "cross"
                        : ("cross".equals(crosshairMode) ? "circle" : "off"));
                host.onCrosshair(crosshairMode);
                host.onCommandSilent("SET_CROSSHAIR " + crosshairMode);
                if (lastSt != null) applyBento(lastSt, optCfg());
                break;
            }
            case "dsp": {
                JSONObject pcfg = optCfg();
                boolean spOn = "1".equals(pcfg.optString("speaker", "1"));
                if (!spOn) {
                    putOptCfg("speaker", "1");
                    putOptSt("dsp_preset", "std");
                    applyBento(lastSt, pcfg);
                    host.onCommandSilent("SET speaker 1");
                    host.onCommand("DSP_PRESET std");
                } else {
                    String p = lastSt != null ? lastSt.optString("dsp_preset", "std") : "std";
                    String next = "std".equals(p) ? "bass" : ("bass".equals(p) ? "voice" : ("voice".equals(p) ? "night" : "std"));
                    putOptSt("dsp_preset", next);
                    applyBento(lastSt, pcfg);
                    host.onCommand("DSP_PRESET " + next);
                }
                break;
            }
            case "standby": host.onStandby(); break;
        }
    }

    private void applyBento(JSONObject st, JSONObject cfg) {
        if (tvHeroFps == null) return;
        String sig = (isAynOn() ? "1|" : "0|")
                + cfg.optString("panel_order", DEFAULT_PANEL_ORDER)
                + "|" + cfg.optString("panel_hidden", "");
        if (!editingTiles && !sig.equals(lastTileCfgSig)) {
            populateBentoGrid();
        }
        if (editingTiles) return;
        int hz = st.optInt("hz", 120);
        int curAcc = acc();
        if (hz != lastHeroHz || curAcc != lastHeroAcc) {
            lastHeroHz = hz;
            lastHeroAcc = curAcc;
            tvHeroPill.setText(I18n.tr(hz <= 60 ? "60 Hz mode" : "120 Hz mode"));
            tvHeroPill.setTextColor(onAcc());
            tvHeroPill.setBackground(VoimaStyle.card(curAcc, 999 * dp));
        }

        boolean hasGame = !st.optString("pkg", "").isEmpty();
        double fps = st.optDouble("fps", 0.0);
        double shownFps = (hasGame && fps > 0.5) ? fps : hz;
        VoimaStyle.setTextIfChanged(tvHeroFps, String.format(Locale.US, "%.0f", shownFps));
        if (heroSpark != null) heroSpark.push((float) shownFps);
        if (tvHeroFt != null) {
            double ft = st.optDouble("ft_avg", 0.0);
            if (ft <= 0.1 && shownFps > 0.5) ft = 1000.0 / shownFps;
            VoimaStyle.setTextIfChanged(tvHeroFt, String.format(Locale.US, "%.0f ms", ft));
        }

        VoimaStyle.setTextIfChanged(tvBentoTemp, st.optInt("max_t", 0) + "°C");
        VoimaStyle.setTextIfChanged(tvBentoFan, st.optInt("fan_pct", 0) + "%");

        // 4 Mini Rings (dynamic hardware ceilings from daemon, zero hardcoded SoC clocks)
        JSONArray cm = st.optJSONArray("cpu_mhz");
        JSONArray cmax = st.optJSONArray("cpu_max");
        int peakCpu = 0, peakMax = 0;
        if (cm != null) {
            for (int i = 0; i < cm.length(); i++) peakCpu = Math.max(peakCpu, cm.optInt(i, 0));
        }
        if (cmax != null) {
            for (int i = 0; i < cmax.length(); i++) peakMax = Math.max(peakMax, cmax.optInt(i, 0));
        }
        ringCpu.setData(peakCpu / (float) Math.max(1000, peakMax), String.format(Locale.US, "%.2f", peakCpu / 1000f));

        int gpuM = st.optInt("gpu_mhz", 0);
        int gpuMax = Math.max(1, st.optInt("gpu_max", 680));
        ringGpu.setData(gpuM / (float) gpuMax, String.valueOf(gpuM));

        double w = st.optDouble("bat_w", 0.0);
        boolean chg = st.optBoolean("bat_chg", false);
        ringPwr.setData((float) (Math.abs(w) / 15.0), String.format(Locale.US, "%s%.1f", chg ? "+" : "-", Math.abs(w)));

        int ramU = st.optInt("ram_used", 0);
        int ramT = Math.max(1, st.optInt("ram_total", 8192));
        ringRam.setData(ramU / (float) ramT, String.format(Locale.US, "%.2f", ramU / 1024f));

        // Page 0 tiles (AYN Thor Stock 1:1 layout)
        int flMode = st.optInt("focus_lock_mode", st.optBoolean("focus_lock", false) ? 1 : 0);
        String flLbl = flMode == 1 ? I18n.tr("Lock Top") : (flMode == 2 ? I18n.tr("Lock Bottom") : I18n.tr("Auto-lock"));
        styleBentoTile("focus", flMode != 0, flLbl);

        String pm = st.optString("perf_mode", "auto");
        String pmLbl;
        switch (pm) {
            case "standard": pmLbl = I18n.tr("Standard"); break;
            case "performance": pmLbl = I18n.tr("Performance"); break;
            case "high": pmLbl = I18n.tr("High Perf"); break;
            case "cool": pmLbl = I18n.tr("Cool"); break;
            case "max": pmLbl = I18n.tr("Max"); break;
            default: pmLbl = I18n.tr("Auto"); break;
        }
        styleBentoTile("perf", !"standard".equals(pm), pmLbl);

        int fm = st.optInt("fan_manual", -1);
        String fp = cfg.optString("fan_profile", "cool");
        String fpLbl;
        if (fm >= 0) {
            fpLbl = I18n.tr("Custom") + " " + fm + "%";
        } else switch (fp) {
            case "off": fpLbl = I18n.tr("Off"); break;
            case "quiet": fpLbl = I18n.tr("Quiet"); break;
            case "balanced": fpLbl = I18n.tr("Balanced"); break;
            case "cool": fpLbl = I18n.tr("Cool"); break;
            case "max": fpLbl = I18n.tr("Max"); break;
            default: fpLbl = I18n.tr("Balanced"); break;
        }
        styleBentoTile("fan", fm >= 0 || !"off".equals(fp), fpLbl);

        styleBentoTile("ram", false, I18n.tr("Clean RAM"));

        int po = st.optInt("pad_ovr", -1);
        String padLbl = po < 0 ? "ABXY" : (po == 1 ? "Nintendo" : (po == 2 ? I18n.tr("Off") : "Xbox / PS5"));
        styleBentoTile("pad", po == 0 || po == 1, padLbl);

        styleBentoTile("direct_pwr", st.optBoolean("direct_power", false), I18n.tr("Direct Power"));
        styleBentoTile("vib", st.optBoolean("vib_on", true), I18n.tr("Vibration"));

        String lm = cfg.optString("led_mode", "ambient");
        String lmLbl = "off".equals(lm) ? I18n.tr("LED Off")
                : ("static".equals(lm) ? I18n.tr("Static")
                : ("system".equals(lm) ? I18n.tr("AYN LED") : I18n.tr("Ambient LED")));
        styleBentoTile("led", !"off".equals(lm), lmLbl);

        // Page 1 tiles
        int cap = st.optInt("fps_cap", 0);
        styleBentoTile("hz", true, cap == 0 ? I18n.tr("Auto Hz") : cap + " FPS");
        styleBentoTile("wifi", st.optBoolean("wifi_on", false), "Wi-Fi");
        styleBentoTile("bt", st.optBoolean("bt_on", false), "Bluetooth");
        styleBentoTile("shot", false, I18n.tr("Screenshot"));
        boolean rec = st.optBoolean("recording", false);
        styleBentoTile("clip", rec, I18n.tr(rec ? "Stop Clip" : "Record Clip"));
        boolean dark = lastSys != null && "1".equals(lastSys.optString("night", "1"));
        styleBentoTile("night", dark, I18n.tr("Dark Mode"));
        styleBentoTile("xhair", !"off".equals(crosshairMode),
                "off".equals(crosshairMode) ? I18n.tr("Crosshair") : I18n.tr(
                        "dot".equals(crosshairMode) ? "Dot" : ("cross".equals(crosshairMode) ? "Cross" : "Circle")));
        boolean spOn = "1".equals(cfg.optString("speaker", "1"));
        String dp = st.optString("dsp_preset", "std");
        String dpLbl = !spOn ? I18n.tr("DSP Off")
                : ("bass".equals(dp) ? I18n.tr("Bass +4")
                : ("voice".equals(dp) ? I18n.tr("Voice") : ("night".equals(dp) ? I18n.tr("Night") : I18n.tr("Audio DSP"))));
        styleBentoTile("dsp", spOn, dpLbl);
        styleBentoTile("standby", false, I18n.tr("Standby"));

        updateBlankButtons();
    }

    private void styleBentoTile(String id, boolean on, String label) {
        OdinWidgets.IconBadge b = bentoIcons.get(id);
        if (b != null) b.setState(on, acc());
        TextView t = bentoLabels.get(id);
        if (t != null) {
            VoimaStyle.setTextIfChanged(t, label);
            VoimaStyle.setTextColorIfChanged(t, on ? WHITE : VoimaStyle.SUB);
        }
    }

    private void updateBlankButtons() {
        styleBentoTile("blk_bot", botBlanked, I18n.tr(botBlanked ? "Wake Bottom" : "Blank Bottom"));
        styleBentoTile("blk_top", topBlanked, I18n.tr(topBlanked ? "Wake Top" : "Blank Top"));
    }

    // ─── DOCK TAB 2: QUICK BRIGHTNESS & VOLUME SLIDERS ────────────────────────

    private void buildBrightness() {
        LinearLayout c1 = bentoCard();
        c1.setPadding(16 * dp, 14 * dp, 16 * dp, 14 * dp);

        LinearLayout hTop = new LinearLayout(c);
        hTop.setOrientation(HORIZONTAL);
        hTop.setGravity(Gravity.CENTER_VERTICAL);
        hTop.addView(tv(I18n.tr("Top screen"), 13.5f, TXT, true),
                new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
        lblBriTop = tv("50%", 13.5f, acc(), true);
        LinearLayout.LayoutParams lpLbl = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        lpLbl.rightMargin = 8 * dp;
        hTop.addView(lblBriTop, lpLbl);
        btnJoinBri = pillBtn(I18n.tr("Join"), CARD2, MUTED, BORDER, v -> {
            joinBri = !joinBri;
            updateJoinPill();
        });
        btnJoinBri.setPadding(10 * dp, 5 * dp, 10 * dp, 5 * dp);
        hTop.addView(btnJoinBri);
        c1.addView(hTop);

        sbBriTop = seekBar(50, (p, fin) -> {
            dragBriTop = !fin;
            lblBriTop.setText(p + "%");
            if (joinBri && sbBriBot != null) {
                sbBriBot.setProgress(p);
                lblBriBot.setText(p + "%");
            }
            sendThrottled((joinBri ? "SET_BRI both " : "SET_BRI top ") + p, fin);
        });
        c1.addView(sbBriTop, topLp(6 * dp));

        LinearLayout hBot = new LinearLayout(c);
        hBot.setOrientation(HORIZONTAL);
        hBot.addView(tv(I18n.tr("Bottom screen"), 13.5f, TXT, true),
                new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
        lblBriBot = tv("50%", 13.5f, acc(), true);
        hBot.addView(lblBriBot);
        c1.addView(hBot, topLp(14 * dp));

        sbBriBot = seekBar(50, (p, fin) -> {
            dragBriBot = !fin;
            lblBriBot.setText(p + "%");
            if (joinBri && sbBriTop != null) {
                sbBriTop.setProgress(p);
                lblBriTop.setText(p + "%");
            }
            sendThrottled((joinBri ? "SET_BRI both " : "SET_BRI bot ") + p, fin);
        });
        c1.addView(sbBriBot, topLp(6 * dp));

        LinearLayout hVol = new LinearLayout(c);
        hVol.setOrientation(HORIZONTAL);
        hVol.addView(tv(I18n.tr("Media Volume"), 13.5f, TXT, true),
                new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
        lblVol = tv("--%", 13.5f, acc(), true);
        hVol.addView(lblVol);
        c1.addView(hVol, topLp(14 * dp));

        sbVol = seekBar(50, (p, fin) -> {
            dragVol = !fin;
            lblVol.setText(p + "%");
            if (audio != null) {
                int max = Math.max(1, audio.getStreamMaxVolume(AudioManager.STREAM_MUSIC));
                audio.setStreamVolume(AudioManager.STREAM_MUSIC, Math.round(p * max / 100f), 0);
            }
        });
        c1.addView(sbVol, topLp(6 * dp));
        bodyBox.addView(c1);

        LinearLayout c2 = bentoCard();
        c2.setPadding(12 * dp, 12 * dp, 12 * dp, 12 * dp);
        LinearLayout row = new LinearLayout(c);
        row.setOrientation(HORIZONTAL);
        row.addView(pillBtn(I18n.tr("Blank Bottom"), CARD2, TXT, BORDER, v -> host.onToggleBlankBot()),
                weightLp(1f, 0, 8 * dp));
        row.addView(pillBtn(I18n.tr("Blank Top"), CARD2, TXT, BORDER, v -> host.onToggleBlankTop()),
                weightLp(1f, 0, 8 * dp));
        row.addView(pillBtn(I18n.tr("Standby Clock"), CARD2, TXT, BORDER, v -> host.onStandby()),
                weightLp(1f, 0, 0));
        c2.addView(row);
        bodyBox.addView(c2, topLp(10 * dp));
        updateJoinPill();
    }

    private void applyBrightness(JSONObject st) {
        if (sbBriTop != null && !dragBriTop) {
            int p = clamp(st.optInt("bri_top", 50), 0, 100);
            sbBriTop.setProgress(p);
            lblBriTop.setText(p + "%");
        }
        if (sbBriBot != null && !dragBriBot) {
            int p = clamp(st.optInt("bri_bot", 50), 0, 100);
            sbBriBot.setProgress(p);
            lblBriBot.setText(p + "%");
        }
        if (sbVol != null && !dragVol && audio != null) {
            int max = Math.max(1, audio.getStreamMaxVolume(AudioManager.STREAM_MUSIC));
            int pct = Math.round(audio.getStreamVolume(AudioManager.STREAM_MUSIC) * 100f / max);
            sbVol.setProgress(pct);
            lblVol.setText(pct + "%");
        }
    }

    private LinearLayout bentoCard() {
        LinearLayout l = new LinearLayout(c);
        l.setOrientation(VERTICAL);
        l.setBackground(VoimaStyle.card(CARD, 24 * dp));
        return l;
    }

    // ─── TAB 1: MONITOR ───────────────────────────────────────────────────────

    private void buildMonitor() {
        // Row 1: 3 Ring Gauges (Frame rate, Temperature, RAM used)
        LinearLayout gRow = new LinearLayout(c);
        gRow.setOrientation(HORIZONTAL);

        gFps = new GaugeView(c, I18n.tr("Frame rate"));
        subFps = tv("-- ms avg", 10, MUTED, false);
        gRow.addView(gaugeCard(gFps, subFps), weightLp(1f, 0, 6 * dp));

        gTemp = new GaugeView(c, I18n.tr("Temperature"));
        subTemp = tv("CPU --° · GPU --°", 10, MUTED, false);
        gRow.addView(gaugeCard(gTemp, subTemp), weightLp(1f, 0, 6 * dp));

        gRam = new GaugeView(c, I18n.tr("RAM used"));
        subRam = tv("-- free · DDR --", 10, MUTED, false);
        gRow.addView(gaugeCard(gRam, subRam), weightLp(1f, 0, 0));

        bodyBox.addView(gRow);

        // Row 2: Frame time / FPS sparkline
        LinearLayout spCard = card();
        LinearLayout spHdr = new LinearLayout(c);
        spHdr.setOrientation(HORIZONTAL);
        spHdr.addView(tv(I18n.tr("Frame time"), 12, TXT, true),
                new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
        tvSparkHdr = tv("-- fps · -- ms", 11, MUTED, false);
        spHdr.addView(tvSparkHdr);
        spCard.addView(spHdr);

        spark = new GaugeView.SparkView(c, 0f, 120f, acc());
        LinearLayout.LayoutParams splp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, 30 * dp);
        splp.topMargin = 3 * dp;
        spCard.addView(spark, splp);
        bodyBox.addView(spCard, topLp(6 * dp));

        // Row 3: 4-column Clocks (Little / Mid / Big / GPU)
        LinearLayout clkCard = card();
        clkCard.addView(tv(I18n.tr("Clocks"), 12, TXT, true));
        LinearLayout cols = new LinearLayout(c);
        cols.setOrientation(HORIZONTAL);
        String[] names = {I18n.tr("Little"), I18n.tr("Mid"), I18n.tr("Big"), "GPU"};
        for (int i = 0; i < 4; i++) {
            LinearLayout col = new LinearLayout(c);
            col.setOrientation(VERTICAL);
            col.setGravity(Gravity.CENTER_HORIZONTAL);
            col.addView(tv(names[i], 10.5f, MUTED, false));
            clkMhz[i] = tv("-- MHz", 13.5f, i == 3 ? acc() : TXT, true);
            clkMhz[i].setGravity(Gravity.CENTER);
            clkSub[i] = tv("--% · lim --", 9.5f, MUTED, false);
            clkSub[i].setGravity(Gravity.CENTER);
            col.addView(clkMhz[i]);
            col.addView(clkSub[i]);
            cols.addView(col, weightLp(1f, 0, 0));
        }
        clkCard.addView(cols, topLp(3 * dp));
        bodyBox.addView(clkCard, topLp(6 * dp));

        // Row 4: What it's doing (live daemon log tail)
        LinearLayout logCard = card();
        logCard.addView(tv(I18n.tr("What it's doing"), 11.5f, TXT, true));
        tvLogs = tv(I18n.tr("Loading..."), 10.5f, MUTED, false);
        tvLogs.setTypeface(Typeface.MONOSPACE);
        tvLogs.setMaxLines(2);
        logCard.addView(tvLogs, topLp(2 * dp));
        bodyBox.addView(logCard, topLp(6 * dp));

        // Row 5: Quick action strip
        LinearLayout actRow = new LinearLayout(c);
        actRow.setOrientation(HORIZONTAL);
        btnPause = pillBtn(I18n.tr("Pause"), CARD2, TXT, BORDER, v -> host.onCommand("PAUSE_GAME"));
        actRow.addView(btnPause, weightLp(1f, 0, 6 * dp));
        actRow.addView(pillBtn(I18n.tr("Screenshot"), acc(), onAcc(), acc(), v -> host.onCommand("SCREENSHOT")),
                weightLp(1f, 0, 6 * dp));
        actRow.addView(pillBtn(I18n.tr("Flush RAM"), CARD2, TXT, BORDER, v -> host.onCommand("ACTION ramboost")),
                weightLp(1f, 0, 6 * dp));
        actRow.addView(pillBtn(I18n.tr("Standby"), CARD2, TXT, BORDER, v -> host.onStandby()),
                weightLp(1f, 0, 0));
        bodyBox.addView(actRow, topLp(6 * dp));

        // Row 6: Instant Replay + Save Clip + Shot Mode (Both / Top)
        LinearLayout capRow = new LinearLayout(c);
        capRow.setOrientation(HORIZONTAL);
        btnReplay = pillBtn(I18n.tr("Replay"), CARD2, TXT, BORDER, v -> {
            boolean next = !(lastSt != null && lastSt.optBoolean("replay", false));
            putOptSt("replay", next);
            if (lastSt != null) applyMonitor(lastSt, lastLogs);
            host.onCommand("SET_REPLAY " + (next ? "on" : "off"));
        });
        capRow.addView(btnReplay, weightLp(1f, 0, 6 * dp));
        capRow.addView(pillBtn(I18n.tr("Save Clip"), CARD2, TXT, BORDER, v -> host.onCommand("SAVE_CLIP")),
                weightLp(1f, 0, 6 * dp));
        btnShotBoth = pillBtn(I18n.tr("Both screens"), CARD2, TXT, BORDER, v -> {
            boolean next = !(lastSt == null || lastSt.optBoolean("shot_both", true));
            putOptSt("shot_both", next);
            if (lastSt != null) applyMonitor(lastSt, lastLogs);
            host.onCommand("SET_SHOT_MODE " + (next ? "both" : "top"));
        });
        capRow.addView(btnShotBoth, weightLp(1f, 0, 0));
        bodyBox.addView(capRow, topLp(6 * dp));
        bodyBox.addView(toggleRow("replay_games_only", "Replay (Games Only)",
                "Auto-arm in-RAM instant replay ring only while a game is running",
                "SET replay_games_only "), topLp(6 * dp));
    }

    private LinearLayout gaugeCard(GaugeView g, TextView sub) {
        LinearLayout box = card();
        box.setGravity(Gravity.CENTER_HORIZONTAL);
        box.setPadding(6 * dp, 4 * dp, 6 * dp, 4 * dp);
        box.addView(g, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 76 * dp));
        sub.setGravity(Gravity.CENTER);
        sub.setSingleLine(true);
        box.addView(sub);
        return box;
    }

    private void applyMonitor(JSONObject st, JSONArray logs) {
        if (gFps == null) return;
        double fps = st.optDouble("fps", 0.0);
        int target = Math.max(30, st.optInt("target_fps", 60));
        double ftAvg = st.optDouble("ft_avg", 0.0);
        double ftWorst = st.optDouble("ft_worst", 0.0);
        boolean hasGame = !st.optString("pkg", "").isEmpty();
        int fpsCol = !hasGame ? MUTED : (fps >= target * 0.92 ? GREEN : fps >= target * 0.7 ? acc() : 0xFFFF5A4F);
        gFps.setData(hasGame ? (float) (fps / target) : 0f,
                hasGame ? String.format(Locale.US, "%.0f", fps) : "--",
                hasGame ? ("/" + target + " fps") : I18n.tr("Idle"),
                fpsCol);
        VoimaStyle.setTextIfChanged(subFps, hasGame && ftAvg > 0
                ? String.format(Locale.US, "%.1f ms · max %.0f", ftAvg, ftWorst)
                : (st.optInt("hz", 120) + " Hz"));

        int maxT = st.optInt("max_t", 0);
        int lim = 85;
        JSONObject cfg = st.optJSONObject("cfg");
        if (cfg != null) {
            lim = parseInt(cfg.optString("temp_limit", "85"), 85);
            setSw("replay_games_only", "1".equals(cfg.optString("replay_games_only", "0")));
        }
        gTemp.setData(maxT / 100f, maxT + "°", I18n.limitLabel(lim),
                GaugeView.heatColor(maxT, 55, 72, Math.max(78, lim)));
        VoimaStyle.setTextIfChanged(subTemp, String.format(Locale.US, "C %d° · G %d° · %drpm",
                st.optInt("cpu_t", 0), st.optInt("gpu_t", 0), st.optInt("fan_rpm", 0)));

        int rUsed = st.optInt("ram_used", 0);
        int rTot = Math.max(1, st.optInt("ram_total", 1));
        int rAvail = st.optInt("ram_avail", 0);
        float rFrac = rUsed / (float) rTot;
        gRam.setData(rFrac, String.format(Locale.US, "%.1fG", rUsed / 1024f),
                String.format(Locale.US, "/%.0fG", rTot / 1024f),
                rFrac > 0.85f ? VoimaStyle.RED : rFrac > 0.72f ? acc() : GREEN);
        VoimaStyle.setTextIfChanged(subRam, String.format(Locale.US, "%.1fG free · PSI %.1f%%",
                rAvail / 1024f, st.optDouble("psi", 0.0)));

        if (spark != null) {
            spark.push(hasGame ? (float) fps : (float) maxT);
            VoimaStyle.setTextIfChanged(tvSparkHdr, hasGame
                    ? String.format(Locale.US, "%.1f fps · %.1f ms avg · %.0f ms max", fps, ftAvg, ftWorst)
                    : String.format(Locale.US, "%s · %d°C · DDR %d MHz",
                            I18n.tr("Temp"), maxT, st.optInt("ddr_mhz", 0)));
        }

        JSONArray cm = st.optJSONArray("cpu_mhz");
        JSONArray cu = st.optJSONArray("cpu_util");
        JSONArray cc = st.optJSONArray("cpu_cap");
        JSONArray cerr = st.optJSONArray("cpu_cap_err");
        for (int i = 0; i < 3; i++) {
            int m = cm != null ? cm.optInt(i, 0) : 0;
            int u = cu != null ? cu.optInt(i, 0) : 0;
            int cap = cc != null ? cc.optInt(i, 0) : 0;
            boolean bad = cerr != null && cerr.optBoolean(i, false);
            VoimaStyle.setTextIfChanged(clkMhz[i], m + " MHz");
            VoimaStyle.setTextIfChanged(clkSub[i], cap > 0 ? String.format(Locale.US, "%d%% · ≤%d", u, cap)
                    : String.format(Locale.US, "%d%%", u));
            VoimaStyle.setTextColorIfChanged(clkSub[i], bad ? VoimaStyle.RED : MUTED);
        }
        VoimaStyle.setTextIfChanged(clkMhz[3], st.optInt("gpu_mhz", 0) + " MHz");
        VoimaStyle.setTextIfChanged(clkSub[3], String.format(Locale.US, "%d%% · DDR %d",
                st.optInt("gpu_busy", 0), st.optInt("ddr_mhz", 0)));
        VoimaStyle.setTextColorIfChanged(clkSub[3], st.optBoolean("gpu_cap_err", false) ? VoimaStyle.RED : MUTED);

        boolean paused = st.optBoolean("game_paused", false);
        boolean rep = st.optBoolean("replay", false);
        boolean both = st.optBoolean("shot_both", true);
        int monMask = (paused ? 1 : 0) | (rep ? 2 : 0) | (both ? 4 : 0) | ((acc() & 0xFFFFFF) << 4);
        if (monMask != lastMonBtnMask) {
            lastMonBtnMask = monMask;
            if (btnPause != null) {
                btnPause.setText(I18n.tr(paused ? "Resume" : "Pause"));
                btnPause.setBackground(pill(paused ? acc() : CARD2, paused ? acc() : BORDER, 10 * dp));
                btnPause.setTextColor(paused ? onAcc() : TXT);
            }
            if (btnReplay != null) {
                btnReplay.setBackground(pill(rep ? acc() : CARD2, rep ? acc() : BORDER, 10 * dp));
                btnReplay.setTextColor(rep ? onAcc() : TXT);
            }
            if (btnShotBoth != null) {
                btnShotBoth.setText(I18n.tr(both ? "Both screens" : "Top screen"));
                btnShotBoth.setBackground(pill(both ? acc() : CARD2, both ? acc() : BORDER, 10 * dp));
                btnShotBoth.setTextColor(both ? onAcc() : TXT);
            }
        }

        if (tvLogs != null && logs != null && logs.length() > 0) {
            StringBuilder sb = new StringBuilder();
            int start = Math.max(0, logs.length() - 2);
            for (int i = start; i < logs.length(); i++) {
                if (i > start) sb.append('\n');
                sb.append(logs.optString(i, ""));
            }
            VoimaStyle.setTextIfChanged(tvLogs, sb.toString());
        }
    }

    // ─── TAB 2: PERFORMANCE ───────────────────────────────────────────────────

    private void buildPerf() {
        LinearLayout c1 = card();
        c1.addView(tv(I18n.tr("Frame Rate Cap"), 13, TXT, true));
        c1.addView(segRow("fps_cap", new String[][]{
            {"0", I18n.tr("Auto")},
            {"30", "30"},
            {"40", "40"},
            {"60", "60"},
            {"120", "120"}
        }, v -> host.onCommand("SET_FPS_CAP " + v)), topLp(6 * dp));
        bodyBox.addView(c1);

        JSONObject pcfg = lastSt != null ? lastSt.optJSONObject("cfg") : null;
        String emode = pcfg != null ? pcfg.optString("engine_mode", "thor") : "thor";
        boolean aynOn = "ayn".equals(emode);
        builtEngineMode = emode;
        builtPerfStyle = aynOn ? "ayn" : "thor";

        LinearLayout c2 = card();
        c2.addView(tv(I18n.tr("Performance Mode"), 13, TXT, true));
        if (!aynOn) {
            c2.addView(segRow("perf_mode", new String[][]{
                {"auto", I18n.tr("Auto")},
                {"cool", I18n.tr("Cool")},
                {"max", I18n.tr("Max")}
            }, v -> {
                setSeg("cpu_mode", v);
                setSeg("gpu_mode", v);
                putOptSt("perf_mode", v);
                putOptSt("cpu_mode", v);
                putOptSt("gpu_mode", v);
                host.onCommand("SET_PERF " + v);
            }), topLp(6 * dp));

            c2.addView(tv("CPU", 12, MUTED, true), topLp(8 * dp));
            c2.addView(segRow("cpu_mode", new String[][]{
                {"auto", I18n.tr("Auto")},
                {"cool", I18n.tr("Cool")},
                {"max", I18n.tr("Max")}
            }, v -> host.onCommand("SET_CPU_MODE " + v)), topLp(4 * dp));

            c2.addView(tv("GPU", 12, MUTED, true), topLp(8 * dp));
            c2.addView(segRow("gpu_mode", new String[][]{
                {"auto", I18n.tr("Auto")},
                {"cool", I18n.tr("Cool")},
                {"max", I18n.tr("Max")}
            }, v -> host.onCommand("SET_GPU_MODE " + v)), topLp(4 * dp));
        } else {
            c2.addView(segRow("perf_mode2", new String[][]{
                {"standard", I18n.tr("Standard")},
                {"performance", I18n.tr("Performance")},
                {"high", I18n.tr("High Perf")}
            }, v -> host.onCommand("SET_PERF " + v)), topLp(6 * dp));
        }
        c2.addView(tv(I18n.tr("Render Resolution (Next Launch)"), 12, MUTED, true), topLp(8 * dp));
        c2.addView(segRow("render_res", new String[][]{
            {"1.0", "100%"}, {"0.85", "85%"}, {"0.75", "75%"}, {"0.65", "65%"}, {"0.5", "50%"}
        }, v -> host.onCommand("SET_RES " + v)), topLp(4 * dp));
        bodyBox.addView(c2, topLp(8 * dp));

        if (!"ayn".equals(emode)) {
            LinearLayout c3 = card();
            c3.addView(tv(I18n.tr("Autopilot & Tuning"), 13, TXT, true));
            c3.addView(toggleRow("gov", "Autopilot & Thermal Guard", "Keeps clocks under temperature limit", "SET gov "));
            c3.addView(toggleRow("launch_boost", "Fast App Launches", "Full speed while apps/games load", "SET launch_boost "));
            c3.addView(toggleRow("game_prio", "Game Priority", "Deprioritize background apps in games", "SET game_prio "));
            c3.addView(toggleRow("ram_boost", "RAM Boost", "Reclaim page cache before heavy games", "SET ram_boost "));
            c3.addView(toggleRow("gov_floor", "Clock Floor", "Hold busy cores above idle between frames", "SET gov_floor "));
            bodyBox.addView(c3, topLp(8 * dp));
        }
    }

    private void applyPerf(JSONObject st, JSONObject cfg) {
        String emode = cfg.optString("engine_mode", "thor");
        if (!emode.equals(builtEngineMode)) {
            selectTab("perf");
            return;
        }
        int cap = st.optInt("fps_cap", 0);
        String capSel = "1".equals(cfg.optString("gov_hz", "1")) && cap == 0 ? "0"
                : (cap > 0 ? String.valueOf(cap) : String.valueOf(st.optInt("hz", 120)));
        setSeg("fps_cap", capSel);
        String pm = st.optString("perf_mode", "auto");
        setSeg("perf_mode", pm);
        setSeg("perf_mode2", pm);
        setSeg("cpu_mode", st.optString("cpu_mode", "auto"));
        setSeg("gpu_mode", st.optString("gpu_mode", "auto"));
        setSeg("render_res", st.optString("render_res", "1.0"));
        setSw("gov", "1".equals(cfg.optString("gov", "1")));
        setSw("launch_boost", "1".equals(cfg.optString("launch_boost", "1")));
        setSw("game_prio", "1".equals(cfg.optString("game_prio", "1")));
        setSw("ram_boost", "1".equals(cfg.optString("ram_boost", "1")));
        setSw("gov_floor", "1".equals(cfg.optString("gov_floor", "0")));
    }

    // ─── TAB 3: DISPLAY ───────────────────────────────────────────────────────

    private void buildDisplay() {
        LinearLayout c1 = card();
        LinearLayout hTop = new LinearLayout(c);
        hTop.setOrientation(HORIZONTAL);
        hTop.setGravity(Gravity.CENTER_VERTICAL);
        hTop.addView(tv(I18n.tr("Top screen"), 13, TXT, true),
                new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
        lblBriTop = tv("50%", 13, acc(), true);
        LinearLayout.LayoutParams lpLbl = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        lpLbl.rightMargin = 8 * dp;
        hTop.addView(lblBriTop, lpLbl);
        btnJoinBri = pillBtn(I18n.tr("Join"), CARD2, MUTED, BORDER, v -> {
            joinBri = !joinBri;
            updateJoinPill();
        });
        btnJoinBri.setPadding(10 * dp, 5 * dp, 10 * dp, 5 * dp);
        hTop.addView(btnJoinBri);
        c1.addView(hTop);

        sbBriTop = seekBar(50, new SeekCb() {
            @Override public void onMove(int p, boolean fin) {
                dragBriTop = !fin;
                lblBriTop.setText(p + "%");
                if (joinBri && sbBriBot != null) {
                    sbBriBot.setProgress(p);
                    lblBriBot.setText(p + "%");
                }
                sendThrottled((joinBri ? "SET_BRI both " : "SET_BRI top ") + p, fin);
            }
        });
        c1.addView(sbBriTop, topLp(6 * dp));

        LinearLayout hBot = new LinearLayout(c);
        hBot.setOrientation(HORIZONTAL);
        hBot.setGravity(Gravity.CENTER_VERTICAL);
        hBot.addView(tv(I18n.tr("Bottom screen"), 13, TXT, true),
                new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
        lblBriBot = tv("50%", 13, acc(), true);
        hBot.addView(lblBriBot);
        c1.addView(hBot, topLp(10 * dp));

        sbBriBot = seekBar(50, new SeekCb() {
            @Override public void onMove(int p, boolean fin) {
                dragBriBot = !fin;
                lblBriBot.setText(p + "%");
                if (joinBri && sbBriTop != null) {
                    sbBriTop.setProgress(p);
                    lblBriTop.setText(p + "%");
                }
                sendThrottled((joinBri ? "SET_BRI both " : "SET_BRI bot ") + p, fin);
            }
        });
        c1.addView(sbBriBot, topLp(6 * dp));
        bodyBox.addView(c1);

        LinearLayout c2 = card();
        c2.addView(tv(I18n.tr("Screen Controls"), 13, TXT, true));
        c2.addView(toggleRow("gov_hz", "Auto Refresh Rate", "60/120 Hz per game (restored on exit)", "SET gov_hz "));
        LinearLayout row = new LinearLayout(c);
        row.setOrientation(HORIZONTAL);
        row.addView(pillBtn(I18n.tr("Dark Mode"), CARD2, TXT, BORDER, v -> {
            boolean next = !(lastSys != null && "1".equals(lastSys.optString("night", "1")));
            putOptSys("night", next ? "1" : "0");
            host.onCommand("SYS_SET night " + (next ? "1" : "0"));
        }), weightLp(1f, 0, 6 * dp));
        row.addView(pillBtn(I18n.tr("Blank Bottom"), CARD2, TXT, BORDER, v -> host.onToggleBlankBot()),
                weightLp(1f, 0, 6 * dp));
        row.addView(pillBtn(I18n.tr("Blank Top"), CARD2, TXT, BORDER, v -> host.onToggleBlankTop()),
                weightLp(1f, 0, 6 * dp));
        row.addView(pillBtn(I18n.tr("Standby Clock"), CARD2, TXT, BORDER, v -> host.onStandby()),
                weightLp(1f, 0, 0));
        c2.addView(row, topLp(8 * dp));
        c2.addView(tv(I18n.tr("Auto Heat Dim"), 12, MUTED, true), topLp(8 * dp));
        c2.addView(segRow("heat_dim", new String[][]{
            {"1", I18n.tr("On")}, {"0", I18n.tr("Off")}
        }, v -> host.onCommand("SET_HEAT_DIM " + v)), topLp(4 * dp));
        c2.addView(tv(I18n.tr("Adaptive HDR"), 12, MUTED, true), topLp(8 * dp));
        c2.addView(segRow("hdr", new String[][]{
            {"off", I18n.tr("Off")}, {"auto", "Auto"}, {"low", I18n.tr("Low")}, {"med", I18n.tr("Med")}, {"high", I18n.tr("High")}
        }, v -> host.onCommand("SET_HDR " + v)), topLp(4 * dp));
        bodyBox.addView(c2, topLp(8 * dp));

        // Saturation (50-160%) + 20 Screen Filters
        LinearLayout c3 = card();
        LinearLayout sh = new LinearLayout(c);
        sh.setOrientation(HORIZONTAL);
        sh.addView(tv(I18n.tr("Saturation"), 13, TXT, true),
                new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
        lblSat = tv("100%", 13, acc(), true);
        sh.addView(lblSat);
        c3.addView(sh);

        sbSat = seekBar(50, new SeekCb() {
            @Override public void onMove(int p, boolean fin) {
                dragSat = !fin;
                int sat = 50 + Math.round(p * 110f / 100f);
                lblSat.setText(sat + "%");
                sendThrottled("SET_SAT " + sat, fin);
            }
        });
        c3.addView(sbSat, topLp(4 * dp));

        c3.addView(tv(I18n.tr("Screen Filters"), 13, TXT, true), topLp(8 * dp));
        Map<String, TextView> fltMap = new LinkedHashMap<>();
        for (int r = 0; r < FILTERS.length; r += 5) {
            LinearLayout fRow = new LinearLayout(c);
            fRow.setOrientation(HORIZONTAL);
            for (int k = 0; k < 5 && r + k < FILTERS.length; k++) {
                final String fid = FILTERS[r + k][0];
                TextView fb = pillBtn(I18n.tr(FILTERS[r + k][1]), CARD2, TXT, BORDER, v -> {
                    setSeg("filter", fid);
                    host.onFilterPattern(fid);
                    host.onCommand("SET_FILTER " + fid);
                });
                fb.setTextSize(11);
                fb.setPadding(4 * dp, 7 * dp, 4 * dp, 7 * dp);
                fRow.addView(fb, weightLp(1f, 0, k < 4 ? 5 * dp : 0));
                fltMap.put(fid, fb);
            }
            c3.addView(fRow, topLp(5 * dp));
        }
        segGroups.put("filter", fltMap);
        bodyBox.addView(c3, topLp(8 * dp));
        updateJoinPill();
    }

    private void updateJoinPill() {
        if (btnJoinBri == null) return;
        btnJoinBri.setBackground(pill(joinBri ? acc() : CARD2, joinBri ? acc() : BORDER, 12 * dp));
        btnJoinBri.setTextColor(joinBri ? onAcc() : MUTED);
    }

    private void applyDisplay(JSONObject st, JSONObject cfg) {
        if (sbBriTop != null && !dragBriTop) {
            int p = clamp(st.optInt("bri_top", 50), 0, 100);
            sbBriTop.setProgress(p);
            lblBriTop.setText(p + "%");
        }
        if (sbBriBot != null && !dragBriBot) {
            int p = clamp(st.optInt("bri_bot", 50), 0, 100);
            sbBriBot.setProgress(p);
            lblBriBot.setText(p + "%");
        }
        if (sbSat != null && !dragSat) {
            int sat = clamp(st.optInt("sat", 100), 50, 160);
            sbSat.setProgress(Math.round((sat - 50) * 100f / 110f));
            lblSat.setText(sat + "%");
        }
        setSeg("filter", st.optString("filter", "off"));
        setSw("gov_hz", "1".equals(cfg.optString("gov_hz", "1")));
        setSeg("heat_dim", st.optBoolean("auto_heat_dim", true) ? "1" : "0");
        setSeg("hdr", st.optString("hdr", "off"));
    }

    // ─── TAB 4: LIGHTS ────────────────────────────────────────────────────────

    private void buildLights() {
        LinearLayout c1 = card();
        LinearLayout top = new LinearLayout(c);
        top.setOrientation(HORIZONTAL);
        top.setGravity(Gravity.CENTER_VERTICAL);
        ledPrev = new GaugeView.LedPreviewView(c);
        top.addView(ledPrev, new LinearLayout.LayoutParams(96 * dp, 46 * dp));
        LinearLayout infoCol = new LinearLayout(c);
        infoCol.setOrientation(VERTICAL);
        infoCol.setPadding(8 * dp, 0, 0, 0);
        infoCol.addView(tv(I18n.tr("Live Preview"), 13, TXT, true));
        tvLedInfo = tv("--", 11, MUTED, false);
        infoCol.addView(tvLedInfo);
        top.addView(infoCol, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
        c1.addView(top);

        StrCb pickLedMode = v -> {
            setSeg("led_mode", v);
            setSeg("led_mode2", v);
            putOptCfg("led_mode", v);
            host.onCommand("SET led_mode " + v);
        };
        if (isAynOn()) {
            c1.addView(segRow("led_mode", new String[][]{
                {"system", I18n.tr("System")},
                {"off", I18n.tr("Off")},
                {"static", I18n.tr("Static")},
                {"breath", I18n.tr("Breath")},
                {"rainbow", I18n.tr("Rainbow")}
            }, pickLedMode), topLp(8 * dp));
        } else {
            c1.addView(segRow("led_mode", new String[][]{
                {"off", I18n.tr("Off")},
                {"static", I18n.tr("Static")},
                {"breath", I18n.tr("Breath")},
                {"rainbow", I18n.tr("Rainbow")}
            }, pickLedMode), topLp(8 * dp));
        }

        c1.addView(segRow("led_mode2", new String[][]{
            {"cycle", I18n.tr("Cycle")},
            {"ambient", I18n.tr("Ambient")},
            {"temp", I18n.tr("Temp")},
            {"battery", I18n.tr("Battery")},
            {"fps", "FPS"}
        }, pickLedMode), topLp(6 * dp));
        bodyBox.addView(c1);

        // Swatches + Custom RGB/Hue Picker + Brightness
        LinearLayout c2 = card();
        LinearLayout cHdr = new LinearLayout(c);
        cHdr.setOrientation(HORIZONTAL);
        cHdr.setGravity(Gravity.CENTER_VERTICAL);
        cHdr.addView(tv(I18n.tr("Preset Color"), 12, TXT, true),
                new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
        btnCustomCol = pillBtn(I18n.tr("Custom Color"), showCustomPicker ? acc() : CARD2,
                showCustomPicker ? onAcc() : TXT, showCustomPicker ? acc() : BORDER, v -> {
            showCustomPicker = !showCustomPicker;
            if (customPicker != null) customPicker.setVisibility(showCustomPicker ? VISIBLE : GONE);
            btnCustomCol.setBackground(pill(showCustomPicker ? acc() : CARD2, showCustomPicker ? acc() : BORDER, 10 * dp));
            btnCustomCol.setTextColor(showCustomPicker ? onAcc() : TXT);
        });
        btnCustomCol.setPadding(10 * dp, 5 * dp, 10 * dp, 5 * dp);
        cHdr.addView(btnCustomCol);
        c2.addView(cHdr);

        LinearLayout swRow = new LinearLayout(c);
        swRow.setOrientation(HORIZONTAL);
        swRow.setGravity(Gravity.CENTER_VERTICAL);
        for (int i = 0; i < SWATCHES.length; i++) {
            final String hex = SWATCHES[i];
            int col = 0xFF000000 | Integer.parseInt(hex, 16);
            LinearLayout slot = new LinearLayout(c);
            slot.setGravity(Gravity.CENTER);
            View dot = new View(c);
            dot.setBackground(circle(col, BORDER));
            dot.setOnClickListener(v -> {
                v.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP);
                if (customPicker != null) customPicker.setHex(hex);
                String slotKey = customPicker != null ? customPicker.getActiveSlot() : "both";
                if ("both".equals(slotKey)) {
                    putOptCfg("led_link", "1");
                    putOptCfg("led_c1", hex);
                    putOptCfg("led_c2", hex);
                    host.onCommandSilent("SET led_link 1");
                    host.onCommandSilent("SET led_c1 " + hex);
                    host.onCommandSilent("SET led_c2 " + hex);
                } else {
                    if ("led_c2".equals(slotKey)) {
                        putOptCfg("led_link", "0");
                        host.onCommandSilent("SET led_link 0");
                    }
                    putOptCfg(slotKey, hex);
                    host.onCommandSilent("SET " + slotKey + " " + hex);
                }
                for (Map.Entry<String, View> e : swatchViews.entrySet()) {
                    int cCol = 0xFF000000 | Integer.parseInt(e.getKey(), 16);
                    e.getValue().setBackground(circle(cCol, e.getKey().equals(hex) ? WHITE : BORDER));
                }
                String m = optCfg().optString("led_mode", "static");
                if ("system".equals(m) || "off".equals(m)) {
                    setSeg("led_mode", "static");
                    setSeg("led_mode2", "static");
                    putOptCfg("led_mode", "static");
                    host.onCommand("SET led_mode static");
                }
            });
            slot.addView(dot, new LinearLayout.LayoutParams(32 * dp, 32 * dp));
            swRow.addView(slot, weightLp(1f, 0, 0));
            swatchViews.put(hex, dot);
        }
        c2.addView(swRow, topLp(6 * dp));

        String initHex = lastSt != null && lastSt.optJSONObject("cfg") != null
                ? lastSt.optJSONObject("cfg").optString("led_c1", "ff8a33") : "ff8a33";
        customPicker = new ColorPickerView(
                c,
                new String[]{"both", "led_c1", "led_c2", "led_c3", "led_c4"},
                new String[]{"Both", "Left Stick", "Right Stick", "Cycle 3", "Cycle 4"},
                initHex,
                (slotKey, hex6, fin) -> {
                    if ("both".equals(slotKey)) {
                        putOptCfg("led_link", "1");
                        putOptCfg("led_c1", hex6);
                        putOptCfg("led_c2", hex6);
                        host.onCommandSilent("SET led_link 1");
                        host.onCommandSilent("SET led_c1 " + hex6);
                        host.onCommandSilent("SET led_c2 " + hex6);
                    } else {
                        if ("led_c2".equals(slotKey)) {
                            putOptCfg("led_link", "0");
                            host.onCommandSilent("SET led_link 0");
                        }
                        putOptCfg(slotKey, hex6);
                        host.onCommandSilent("SET " + slotKey + " " + hex6);
                    }
                    String m = optCfg().optString("led_mode", "static");
                    if (fin && ("system".equals(m) || "off".equals(m))) {
                        setSeg("led_mode", "static");
                        setSeg("led_mode2", "static");
                        putOptCfg("led_mode", "static");
                        host.onCommand("SET led_mode static");
                    }
                });
        customPicker.setSlotResolver(slot -> optCfg().optString("both".equals(slot) ? "led_c1" : slot, "ff8a33"));
        customPicker.setVisibility(showCustomPicker ? VISIBLE : GONE);
        c2.addView(customPicker, topLp(8 * dp));

        LinearLayout bHdr = new LinearLayout(c);
        bHdr.setOrientation(HORIZONTAL);
        bHdr.addView(tv(I18n.tr("Brightness (%)"), 12, TXT, true),
                new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
        lblLedBri = tv("40%", 12, acc(), true);
        bHdr.addView(lblLedBri);
        c2.addView(bHdr, topLp(10 * dp));

        sbLedBri = seekBar(40, new SeekCb() {
            @Override public void onMove(int p, boolean fin) {
                dragLedBri = !fin;
                lblLedBri.setText(p + "%");
                sendThrottled("SET led_bri " + p, fin);
            }
        });
        c2.addView(sbLedBri, topLp(4 * dp));
        bodyBox.addView(c2, topLp(8 * dp));
    }

    private void applyLights(JSONObject st, JSONObject cfg) {
        if (ledPrev != null) {
            String led = st.optString("led", "");
            ledPrev.setLedString(led);
            String ledSuffix = "";
            if (!led.isEmpty() && !"off".equalsIgnoreCase(led) && !"system".equalsIgnoreCase(led)) {
                ledSuffix = " · #" + led.replace(",", " / #");
            }
            VoimaStyle.setTextIfChanged(tvLedInfo, cfg.optString("led_mode", "ambient").toUpperCase(Locale.US) + ledSuffix);
        }
        String mode = cfg.optString("led_mode", "ambient");
        setSeg("led_mode", mode);
        setSeg("led_mode2", mode);

        String c1 = cfg.optString("led_c1", "ff8a33").toLowerCase(Locale.US);
        if (!c1.equals(lastSwatchHex)) {
            lastSwatchHex = c1;
            for (Map.Entry<String, View> e : swatchViews.entrySet()) {
                int col = 0xFF000000 | Integer.parseInt(e.getKey(), 16);
                boolean sel = e.getKey().equals(c1);
                e.getValue().setBackground(VoimaStyle.circleRing(col, sel ? WHITE : VoimaStyle.BORDER, sel ? 3 * dp : 1));
            }
        }
        if (sbLedBri != null && !dragLedBri) {
            int p = clamp(parseInt(cfg.optString("led_bri", "40"), 40), 0, 100);
            if (sbLedBri.getProgress() != p) sbLedBri.setProgress(p);
            VoimaStyle.setTextIfChanged(lblLedBri, p + "%");
        }
    }

    // ─── TAB 5: CONTROLS ──────────────────────────────────────────────────────

    private void buildControls() {
        LinearLayout c1 = card();
        c1.addView(tv(I18n.tr("Button layout"), 13, TXT, true));
        c1.addView(segRow("pad", new String[][]{
            {"auto", I18n.tr("Auto")},
            {"xbox", "Xbox / PS5"},
            {"nintendo", "Nintendo"},
            {"off", I18n.tr("Off")}
        }, v -> host.onCommand("SET_PAD " + v)), topLp(6 * dp));
        bodyBox.addView(c1);

        LinearLayout c2 = card();
        c2.addView(tv(I18n.tr("Crosshair"), 13, TXT, true));
        c2.addView(segRow("xhair", new String[][]{
            {"off", I18n.tr("Off")},
            {"dot", I18n.tr("Dot")},
            {"cross", I18n.tr("Cross")},
            {"circle", I18n.tr("Circle")}
        }, v -> {
            crosshairMode = v;
            setSeg("xhair", v);
            host.onCrosshair(v);
            host.onCommandSilent("SET_CROSSHAIR " + v);
        }), topLp(6 * dp));
        c2.addView(tv(I18n.tr("Gyro Aim"), 13, TXT, true), topLp(10 * dp));
        c2.addView(segRow("gyro", new String[][]{
            {"off", I18n.tr("Off")},
            {"low", I18n.tr("Low")},
            {"med", I18n.tr("Med")},
            {"high", I18n.tr("High")}
        }, v -> host.onCommand("SET_GYRO " + v)), topLp(6 * dp));
        c2.addView(tv(I18n.tr("Turbo (~12 Hz)"), 13, TXT, true), topLp(10 * dp));
        c2.addView(segRow("turbo", new String[][]{
            {"off", I18n.tr("Off")},
            {"A", "A"},
            {"B", "B"},
            {"X", "X"},
            {"Y", "Y"},
            {"L1,R1", "L1/R1"}
        }, v -> host.onCommand("SET_TURBO " + v)), topLp(6 * dp));
        bodyBox.addView(c2, topLp(8 * dp));

        LinearLayout c3 = card();
        c3.addView(tv(I18n.tr("Keyboard & AYN Button"), 13, TXT, true));
        c3.addView(toggleRow("bottom_keys", "Thor Keys RS (Bottom-Screen IME)",
                "0 px top keyboard, full OLED keyboard on Display 4", "SET bottom_keys "));
        c3.addView(toggleRow("ayn_dash", "AYN Button → Thor Manager",
                "Press physical AYN button to toggle Display 4 panel", "SET ayn_dash "));
        bodyBox.addView(c3, topLp(8 * dp));
    }

    private void applyControls(JSONObject st, JSONObject cfg) {
        int po = st.optInt("pad_ovr", -1);
        String pKey = po < 0 ? "auto" : (po == 1 ? "nintendo" : po == 2 ? "off" : "xbox");
        setSeg("pad", pKey);
        setSeg("xhair", crosshairMode);
        setSeg("gyro", st.optString("gyro", "off"));
        String tb = st.optString("turbo", "");
        setSeg("turbo", tb.isEmpty() ? "off" : tb);
        setSw("bottom_keys", "1".equals(cfg.optString("bottom_keys", "1")));
        setSw("ayn_dash", "1".equals(cfg.optString("ayn_dash", "1")));
    }

    // ─── TAB 6: AUDIO ─────────────────────────────────────────────────────────

    private void buildAudio() {
        LinearLayout c1 = card();
        LinearLayout vh = new LinearLayout(c);
        vh.setOrientation(HORIZONTAL);
        vh.addView(tv(I18n.tr("Media Volume"), 13, TXT, true),
                new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
        lblVol = tv("--%", 13, acc(), true);
        vh.addView(lblVol);
        c1.addView(vh);

        sbVol = seekBar(50, new SeekCb() {
            @Override public void onMove(int p, boolean fin) {
                dragVol = !fin;
                lblVol.setText(p + "%");
                if (audio != null) {
                    int max = Math.max(1, audio.getStreamMaxVolume(AudioManager.STREAM_MUSIC));
                    audio.setStreamVolume(AudioManager.STREAM_MUSIC, Math.round(p * max / 100f), 0);
                }
            }
        });
        c1.addView(sbVol, topLp(6 * dp));
        bodyBox.addView(c1);

        LinearLayout c2 = card();
        c2.addView(tv(I18n.tr("Speaker DSP (ThorDsp)"), 13, TXT, true));
        c2.addView(toggleRow("speaker", "Enable Speaker DSP",
                "Active on speaker output (auto-off on BT/headphones)", "SET speaker "));
        c2.addView(segRow("dsp", new String[][]{
            {"std", I18n.tr("Standard")},
            {"bass", I18n.tr("Bass +4")},
            {"voice", I18n.tr("Voice")},
            {"night", I18n.tr("Night")}
        }, v -> host.onCommand("DSP_PRESET " + v)), topLp(6 * dp));
        bodyBox.addView(c2, topLp(8 * dp));

        LinearLayout c3 = card();
        c3.addView(toggleRow("sys_mono", "Mono Audio", "Combine left/right channels", "SYS_SET mono "));
        bodyBox.addView(c3, topLp(8 * dp));
    }

    private void applyAudio(JSONObject st, JSONObject cfg) {
        if (sbVol != null && !dragVol && audio != null) {
            int max = Math.max(1, audio.getStreamMaxVolume(AudioManager.STREAM_MUSIC));
            int cur = audio.getStreamVolume(AudioManager.STREAM_MUSIC);
            int pct = Math.round(cur * 100f / max);
            sbVol.setProgress(pct);
            lblVol.setText(pct + "%");
        }
        setSw("speaker", "1".equals(cfg.optString("speaker", "1")));
        setSeg("dsp", st.optString("dsp_preset", "std"));
        if (lastSys != null) setSw("sys_mono", "1".equals(lastSys.optString("mono", "0")));
    }

    // ─── TAB 7: POWER ─────────────────────────────────────────────────────────

    private void buildPower() {
        LinearLayout c1 = card();
        c1.addView(tv(I18n.tr("Fan Profile"), 13, TXT, true));
        c1.addView(toggleRow("gov_fan", "Auto Fan PWM",
                "On = Thor Rust PWM, Off = AYN Stock Fan", "SET gov_fan "));
        c1.addView(segRow("fan_prof", new String[][]{
            {"off", I18n.tr("Off")},
            {"quiet", I18n.tr("Quiet")},
            {"balanced", "Smart"},
            {"cool", "Sport"},
            {"max", I18n.tr("Max")}
        }, v -> host.onCommand("SET fan_profile " + v)), topLp(6 * dp));

        LinearLayout fh = new LinearLayout(c);
        fh.setOrientation(HORIZONTAL);
        fh.setGravity(Gravity.CENTER_VERTICAL);
        fh.addView(tv(I18n.tr("Manual Fan"), 12, TXT, true),
                new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
        lblFan = tv("Auto", 12, acc(), true);
        LinearLayout.LayoutParams flp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        flp.rightMargin = 8 * dp;
        fh.addView(lblFan, flp);
        btnFanAuto = pillBtn(I18n.tr("Auto"), acc(), onAcc(), acc(), v -> host.onCommand("SET_FAN_MANUAL auto"));
        btnFanAuto.setPadding(10 * dp, 4 * dp, 10 * dp, 4 * dp);
        fh.addView(btnFanAuto);
        c1.addView(fh, topLp(10 * dp));

        sbFan = seekBar(0, new SeekCb() {
            @Override public void onMove(int p, boolean fin) {
                dragFan = !fin;
                lblFan.setText(I18n.tr("Manual") + " " + p + "%");
                sendThrottled("SET_FAN_MANUAL " + p, fin);
            }
        });
        c1.addView(sbFan, topLp(4 * dp));
        bodyBox.addView(c1);

        LinearLayout c2 = card();
        LinearLayout ph = new LinearLayout(c);
        ph.setOrientation(HORIZONTAL);
        ph.addView(tv(I18n.tr("Power Limit"), 13, TXT, true),
                new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
        lblPower = tv(I18n.tr("Off"), 13, acc(), true);
        ph.addView(lblPower);
        c2.addView(ph);

        sbPower = seekBar(0, new SeekCb() {
            @Override public void onMove(int p, boolean fin) {
                dragPower = !fin;
                int w = p < 8 ? 0 : (3 + Math.round((p - 8) * 12f / 92f));
                lblPower.setText(w == 0 ? I18n.tr("Off") : (w + " W"));
                sendThrottled("SET_POWER_LIMIT " + w, fin);
            }
        });
        c2.addView(sbPower, topLp(4 * dp));

        c2.addView(tv(I18n.tr("Temperature Limit (°C)"), 13, TXT, true), topLp(8 * dp));
        c2.addView(segRow("tlim", new String[][]{
            {"65", "65°"}, {"70", "70°"}, {"75", "75°"}, {"80", "80°"}, {"85", "85°"}
        }, v -> host.onCommand("SET temp_limit " + v)), topLp(6 * dp));
        bodyBox.addView(c2, topLp(8 * dp));

        LinearLayout c3 = card();
        LinearLayout r = new LinearLayout(c);
        r.setOrientation(HORIZONTAL);

        LinearLayout left = new LinearLayout(c);
        left.setOrientation(VERTICAL);
        left.addView(tv(I18n.tr("Cores"), 12, TXT, true));
        left.addView(segRow("cores", new String[][]{
            {"1", I18n.tr("Auto")},
            {"0", I18n.tr("All on")}
        }, v -> host.onCommand("SET core_park " + v)), topLp(4 * dp));
        r.addView(left, weightLp(1f, 0, 8 * dp));

        LinearLayout right = new LinearLayout(c);
        right.setOrientation(VERTICAL);
        right.addView(tv(I18n.tr("Memory"), 12, TXT, true));
        right.addView(segRow("mem", new String[][]{
            {"1", I18n.tr("Auto")},
            {"0", I18n.tr("Off")}
        }, v -> host.onCommand("SET mem_tune " + v)), topLp(4 * dp));
        r.addView(right, weightLp(1f, 0, 0));

        c3.addView(r);
        bodyBox.addView(c3, topLp(8 * dp));
    }

    private void applyPower(JSONObject st, JSONObject cfg) {
        setSw("gov_fan", "1".equals(cfg.optString("gov_fan", "1")));
        int fm = st.optInt("fan_manual", -1);
        int fp = st.optInt("fan_pct", 0);
        boolean isAuto = fm < 0;
        setSeg("fan_prof", isAuto ? cfg.optString("fan_profile", "cool") : "");
        if (btnFanAuto != null) {
            int fState = (isAuto ? 1 : 0) | ((acc() & 0xFFFFFF) << 2);
            if (fState != lastFanAutoState) {
                lastFanAutoState = fState;
                btnFanAuto.setBackground(pill(isAuto ? acc() : CARD2, isAuto ? acc() : BORDER, 10 * dp));
                btnFanAuto.setTextColor(isAuto ? onAcc() : MUTED);
            }
        }
        if (sbFan != null && !dragFan) {
            int p = clamp(fm >= 0 ? fm : fp, 0, 100);
            if (sbFan.getProgress() != p) sbFan.setProgress(p);
            VoimaStyle.setTextIfChanged(lblFan, fm >= 0
                    ? (I18n.tr("Manual") + " " + fm + "%")
                    : (I18n.tr("Auto") + " (" + fp + "%)"));
        }
        if (sbPower != null && !dragPower) {
            int pw = st.optInt("power_limit_w", 0);
            int p = pw <= 0 ? 0 : (8 + Math.round((pw - 3) * 92f / 12f));
            if (sbPower.getProgress() != p) sbPower.setProgress(p);
            VoimaStyle.setTextIfChanged(lblPower, pw <= 0 ? I18n.tr("Off") : (pw + " W"));
        }
        setSeg("tlim", cfg.optString("temp_limit", "85"));
        setSeg("cores", cfg.optString("core_park", "1"));
        setSeg("mem", cfg.optString("mem_tune", "1"));
    }

    // ─── TAB 8: SYSTEM (AYN Stock Quick Tiles) ────────────────────────────────

    // ─── TABS: APPS, GUIDE & TOP SCREEN VIEWS (v6.2.0 / v5.8.0 Parity) ────────

    private void buildApps() {
        LinearLayout hdr = card();
        TextView info = tv(I18n.tr("Loading apps..."), 12, MUTED, false);
        hdr.addView(info);
        LinearLayout ctrl = new LinearLayout(c);
        ctrl.setOrientation(HORIZONTAL);
        ctrl.addView(pillBtn(I18n.tr("Hide"), CARD2, TXT, BORDER, v -> host.onCommand("DECK_HIDE")), weightLp(1f, 0, 6 * dp));
        ctrl.addView(pillBtn(I18n.tr("Close"), RED_BG, 0xFFFFE4E4, RED_STROKE, v -> host.onCommand("DECK_CLOSE")), weightLp(1f, 0, 0));
        hdr.addView(ctrl, topLp(6 * dp));
        bodyBox.addView(hdr);

        LinearLayout gridCard = card();
        bodyBox.addView(gridCard, topLp(8 * dp));

        host.onQueryJson("DECK_APPS", r -> {
            if (!"apps".equals(curTab)) return;
            JSONArray apps = r != null ? r.optJSONArray("apps") : null;
            if (apps == null || apps.length() == 0) {
                info.setText(I18n.tr("No apps found"));
                return;
            }
            String active = r.optString("active", "");
            info.setText(active.isEmpty() ? (apps.length() + " apps") : ("Active: " + active));
            LinearLayout row = null;
            for (int i = 0; i < apps.length(); i++) {
                JSONObject a = apps.optJSONObject(i);
                if (a == null) continue;
                if (i % 3 == 0) {
                    row = new LinearLayout(c);
                    row.setOrientation(HORIZONTAL);
                    gridCard.addView(row, topLp(i == 0 ? 0 : 6 * dp));
                }
                final String comp = a.optString("comp");
                String label = a.optString("name", a.optString("pkg"));
                TextView btn = pillBtn(label, CARD2, TXT, BORDER, v -> {
                    host.onCommand("DECK_OPEN " + comp);
                    host.onShowGrip();
                });
                btn.setSingleLine(true);
                btn.setEllipsize(TextUtils.TruncateAt.END);
                row.addView(btn, weightLp(1f, 0, (i % 3 < 2) ? 6 * dp : 0));
            }
            int rem = apps.length() % 3;
            if (rem != 0 && row != null) {
                for (int j = rem; j < 3; j++) {
                    row.addView(new View(c), weightLp(1f, 0, 0));
                }
            }
        });
    }

    private void buildGuide() {
        final String gName = lastSt != null && !lastSt.optString("game", "").isEmpty()
                ? lastSt.optString("game") : "Zelda";
        LinearLayout topCard = card();
        topCard.addView(tv(I18n.tr("Guide") + " · " + gName, 13.5f, TXT, true));
        final boolean[] wantVid = {false};
        LinearLayout listCard = card();
        bodyBox.addView(topCard);
        bodyBox.addView(listCard, topLp(8 * dp));

        final Runnable load = () -> {
            listCard.removeAllViews();
            listCard.addView(tv(I18n.tr("Loading guides..."), 12, MUTED, false));
            host.onQueryJson("DECK_GUIDE " + gName, r -> {
                if (!"guide".equals(curTab)) return;
                listCard.removeAllViews();
                JSONArray items = r != null ? r.optJSONArray("items") : null;
                if (items == null) return;
                for (int i = 0; i < items.length(); i++) {
                    JSONObject it = items.optJSONObject(i);
                    if (it == null || it.optBoolean("video", false) != wantVid[0]) continue;
                    final String url = it.optString("url");
                    LinearLayout row = new LinearLayout(c);
                    row.setOrientation(VERTICAL);
                    row.setBackground(pill(CARD2, BORDER, 12 * dp));
                    row.setPadding(12 * dp, 10 * dp, 12 * dp, 10 * dp);
                    row.addView(tv(I18n.tr(it.optString("title")), 13, TXT, true));
                    row.addView(tv(it.optString("src"), 11, MUTED, false));
                    row.setOnClickListener(v -> {
                        host.onCommand("DECK_URL " + url);
                        host.onShowGrip();
                    });
                    listCard.addView(row, topLp(6 * dp));
                }
            });
        };

        LinearLayout modeRow = new LinearLayout(c);
        modeRow.setOrientation(HORIZONTAL);
        TextView bWr = pillBtn(I18n.tr("Written"), acc(), onAcc(), acc(), null);
        TextView bVd = pillBtn(I18n.tr("Videos"), CARD2, TXT, BORDER, null);
        bWr.setOnClickListener(v -> {
            wantVid[0] = false;
            bWr.setBackground(pill(acc(), acc(), 10 * dp)); bWr.setTextColor(onAcc());
            bVd.setBackground(pill(CARD2, BORDER, 10 * dp)); bVd.setTextColor(TXT);
            load.run();
        });
        bVd.setOnClickListener(v -> {
            wantVid[0] = true;
            bVd.setBackground(pill(acc(), acc(), 10 * dp)); bVd.setTextColor(onAcc());
            bWr.setBackground(pill(CARD2, BORDER, 10 * dp)); bWr.setTextColor(TXT);
            load.run();
        });
        modeRow.addView(bWr, weightLp(1f, 0, 6 * dp));
        modeRow.addView(bVd, weightLp(1f, 0, 0));
        topCard.addView(modeRow, topLp(8 * dp));
        load.run();
    }

    private void buildViews() {
        LinearLayout c1 = card();
        c1.addView(tv(I18n.tr("Top Screen Views"), 13.5f, TXT, true));
        TextView tvCur = tv(I18n.tr("Loading..."), 12, MUTED, false);
        c1.addView(tvCur, topLp(4 * dp));

        String[][] presets = {
            {"topleft", "Top Left"}, {"topright", "Top Right"}, {"center", "Center"},
            {"bottomleft", "Bottom Left"}, {"bottomright", "Bottom Right"}, {"full", "Whole Screen"}
        };
        for (int r = 0; r < 2; r++) {
            LinearLayout row = new LinearLayout(c);
            row.setOrientation(HORIZONTAL);
            for (int col = 0; col < 3; col++) {
                final String pv = presets[r * 3 + col][0];
                final String lbl = presets[r * 3 + col][1];
                row.addView(pillBtn(I18n.tr(lbl), CARD2, TXT, BORDER, v -> {
                    host.onCommand("VIEWS_SET " + pv);
                    tvCur.setText(I18n.tr(lbl) + " (" + pv + ")");
                    host.onShowGrip();
                }), weightLp(1f, 0, col < 2 ? 6 * dp : 0));
            }
            c1.addView(row, topLp(8 * dp));
        }
        c1.addView(pillBtn(I18n.tr("Off"), RED_BG, 0xFFFFE4E4, RED_STROKE, v -> {
            host.onCommand("VIEWS_SET");
            tvCur.setText(I18n.tr("Off"));
        }), topLp(8 * dp));
        bodyBox.addView(c1);

        host.onQueryJson("VIEWS_GET", r -> {
            if (!"views".equals(curTab) || r == null) return;
            String sp = r.optString("views", "");
            tvCur.setText(sp.isEmpty() ? I18n.tr("Off") : ("Crop: " + sp));
        });
    }

    private void buildSystem() {
        String[][][] grid = {
            {
                {"wifi", "Wi-Fi"},
                {"bt", "Bluetooth"},
                {"night", "Dark Mode"}
            },
            {
                {"stayon", "Stay Awake"},
                {"shot", "Screenshot"},
                {"swap", "Swap Screens"}
            },
            {
                {"clean", "Clean Cache"},
                {"clip", "Record Clip"},
                {"standby", "Standby"}
            }
        };

        for (int r = 0; r < grid.length; r++) {
            LinearLayout row = new LinearLayout(c);
            row.setOrientation(HORIZONTAL);
            for (int col = 0; col < grid[r].length; col++) {
                final String id = grid[r][col][0];
                TextView tile = pillBtn(I18n.tr(grid[r][col][1]), CARD, TXT, BORDER, v -> onSysTile(id));
                tile.setTextSize(13);
                tile.setPadding(8 * dp, 18 * dp, 8 * dp, 18 * dp);
                row.addView(tile, weightLp(1f, 0, col < 2 ? 8 * dp : 0));
                sysTiles.put(id, tile);
            }
            bodyBox.addView(row, topLp(r == 0 ? 0 : 8 * dp));
        }
    }

    private void onSysTile(String id) {
        switch (id) {
            case "wifi": {
                boolean next = !(lastSt != null && lastSt.optBoolean("wifi_on", false));
                putOptSt("wifi_on", next);
                styleTile("wifi", next);
                host.onCommand("TOGGLE_RADIO wifi");
                break;
            }
            case "bt": {
                boolean next = !(lastSt != null && lastSt.optBoolean("bt_on", false));
                putOptSt("bt_on", next);
                styleTile("bt", next);
                host.onCommand("TOGGLE_RADIO bt");
                break;
            }
            case "night": {
                boolean next = !(lastSys != null && "1".equals(lastSys.optString("night", "1")));
                putOptSys("night", next ? "1" : "0");
                styleTile("night", next);
                host.onCommand("SYS_SET night " + (next ? "1" : "0"));
                break;
            }
            case "stayon": {
                boolean next = !(lastSys != null && "1".equals(lastSys.optString("stayon", "0")));
                putOptSys("stayon", next ? "1" : "0");
                styleTile("stayon", next);
                host.onCommand("SYS_SET stayon " + (next ? "1" : "0"));
                break;
            }
            case "shot": host.onCommand("SCREENSHOT"); break;
            case "swap": host.onCommand("SWAP_SCREENS"); break;
            case "clean": host.onCommand("ACTION clean"); break;
            case "clip": {
                boolean next = !(lastSt != null && lastSt.optBoolean("recording", false));
                putOptSt("recording", next);
                applySystem(lastSt);
                host.onCommand("RECORD_CLIP");
                break;
            }
            case "standby": host.onStandby(); break;
        }
    }

    private void applySystem(JSONObject st) {
        styleTile("wifi", st.optBoolean("wifi_on", false));
        styleTile("bt", st.optBoolean("bt_on", false));
        TextView clipTile = sysTiles.get("clip");
        if (clipTile != null) {
            boolean rec = st.optBoolean("recording", false);
            int rState = rec ? 1 : 0;
            if (rState != lastClipRecState) {
                lastClipRecState = rState;
                clipTile.setText(I18n.tr(rec ? "Stop Clip" : "Record Clip"));
                clipTile.setBackground(pill(rec ? RED_BG : CARD, rec ? RED_STROKE : BORDER, 14 * dp));
                clipTile.setTextColor(rec ? VoimaStyle.RED_TXT : TXT);
            }
        }
        if (lastSys != null) {
            styleTile("night", "1".equals(lastSys.optString("night", "1")));
            styleTile("stayon", "1".equals(lastSys.optString("stayon", "0")));
        }
    }

    private void styleTile(String id, boolean on) {
        TextView t = sysTiles.get(id);
        if (t == null) return;
        int sig = (on ? 1 : 0) | ((acc() & 0xFFFFFF) << 2);
        Integer prev = sysTileState.get(id);
        if (prev != null && prev == sig) return;
        sysTileState.put(id, sig);
        t.setBackground(pill(on ? acc() : CARD, on ? acc() : BORDER, 14 * dp));
        t.setTextColor(on ? onAcc() : TXT);
    }

    // ─── Shared UI Helpers ────────────────────────────────────────────────────

    private interface StrCb { void onPick(String val); }
    private interface SeekCb { void onMove(int pct, boolean finished); }

    private void sendThrottled(String cmd, boolean fin) {
        long now = android.os.SystemClock.uptimeMillis();
        if (fin || now - lastDragMs >= 120) {
            lastDragMs = now;
            host.onCommandSilent(cmd);
        }
    }

    private SeekBar seekBar(int init, SeekCb cb) {
        SeekBar sb = new SeekBar(c);
        sb.setMax(100);
        sb.setProgress(init);
        sb.getProgressDrawable().setColorFilter(new BlendModeColorFilter(acc(), BlendMode.SRC_IN));
        sb.getThumb().setColorFilter(new BlendModeColorFilter(WHITE, BlendMode.SRC_IN));
        sb.setOnSeekBarChangeListener(new SeekBar.OnSeekBarChangeListener() {
            @Override public void onProgressChanged(SeekBar s, int p, boolean fromUser) {
                if (fromUser && !applyingUi) cb.onMove(p, false);
            }
            @Override public void onStartTrackingTouch(SeekBar s) { }
            @Override public void onStopTrackingTouch(SeekBar s) {
                cb.onMove(s.getProgress(), true);
            }
        });
        return sb;
    }

    private LinearLayout segRow(String group, String[][] items, StrCb cb) {
        LinearLayout row = new LinearLayout(c);
        row.setOrientation(HORIZONTAL);
        Map<String, TextView> map = new LinkedHashMap<>();
        for (int i = 0; i < items.length; i++) {
            final String val = items[i][0];
            TextView b = pillBtn(items[i][1], CARD2, TXT, BORDER, v -> {
                setSeg(group, val);
                cb.onPick(val);
            });
            b.setPadding(6 * dp, 9 * dp, 6 * dp, 9 * dp);
            row.addView(b, weightLp(1f, 0, i < items.length - 1 ? 6 * dp : 0));
            map.put(val, b);
        }
        segGroups.put(group, map);
        return row;
    }

    private void setSeg(String group, String val) {
        Map<String, TextView> map = segGroups.get(group);
        if (map == null) return;
        String key = val + "#" + acc();
        if (key.equals(segSelected.get(group))) return;
        segSelected.put(group, key);
        for (Map.Entry<String, TextView> e : map.entrySet()) {
            boolean on = e.getKey().equals(val);
            TextView b = e.getValue();
            b.setBackground(pill(on ? acc() : CARD2, on ? acc() : BORDER, 10 * dp));
            b.setTextColor(on ? onAcc() : TXT);
        }
    }

    private LinearLayout toggleRow(String key, String title, String desc, String cmdPrefix) {
        LinearLayout row = new LinearLayout(c);
        row.setOrientation(HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setPadding(0, 6 * dp, 0, 6 * dp);

        LinearLayout col = new LinearLayout(c);
        col.setOrientation(VERTICAL);
        col.addView(tv(I18n.tr(title), 13, TXT, false));
        col.addView(tv(I18n.tr(desc), 11, MUTED, false));
        row.addView(col, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));

        Switch sw = new Switch(c);
        sw.setOnCheckedChangeListener((btn, on) -> {
            if (applyingUi) return;
            btn.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP);
            String v = on ? "1" : "0";
            if (cmdPrefix.startsWith("SYS_SET ")) {
                String sk = cmdPrefix.substring("SYS_SET ".length()).trim();
                putOptSys(sk, v);
                host.onCommandSilent(cmdPrefix + v);
            } else {
                if (cmdPrefix.startsWith("SET ")) {
                    String ck = cmdPrefix.substring("SET ".length()).trim();
                    putOptCfg(ck, v);
                }
                host.onCommandSilent(cmdPrefix + v);
            }
        });
        row.addView(sw);
        switches.put(key, sw);
        return row;
    }

    private void setSw(String key, boolean on) {
        Switch sw = switches.get(key);
        if (sw != null && sw.isChecked() != on) sw.setChecked(on);
    }

    private LinearLayout card() {
        LinearLayout l = new LinearLayout(c);
        l.setOrientation(VERTICAL);
        l.setBackground(VoimaStyle.card(CARD, 20 * dp));
        l.setPadding(14 * dp, 12 * dp, 14 * dp, 12 * dp);
        return l;
    }

    private TextView tv(String s, float sp, int col, boolean bold) {
        TextView t = new TextView(c);
        t.setText(s);
        t.setTextSize(sp);
        t.setTextColor(col);
        if (bold) t.getPaint().setFakeBoldText(true);
        return t;
    }

    private TextView pillBtn(String s, int fill, int col, int stroke, OnClickListener click) {
        TextView b = tv(s, 12, col, true);
        b.setGravity(Gravity.CENTER);
        b.setPadding(10 * dp, 9 * dp, 10 * dp, 9 * dp);
        b.setBackground(pill(fill, stroke, 10 * dp));
        b.setOnClickListener(v -> {
            v.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP);
            click.onClick(v);
        });
        return b;
    }

    private static GradientDrawable pill(int fill, int unusedStroke, int rad) {
        return VoimaStyle.card(fill, rad);
    }

    private static GradientDrawable circle(int fill, int unusedStroke) {
        return VoimaStyle.circle(fill);
    }

    private LinearLayout.LayoutParams topLp(int top) {
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        lp.topMargin = top;
        return lp;
    }

    private LinearLayout.LayoutParams weightLp(float w, int left, int right) {
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(
                0, ViewGroup.LayoutParams.WRAP_CONTENT, w);
        lp.leftMargin = left;
        lp.rightMargin = right;
        return lp;
    }

    private static int clamp(int v, int lo, int hi) {
        return Math.max(lo, Math.min(hi, v));
    }

    private static int parseInt(String s, int d) {
        try { return Integer.parseInt(s.trim()); } catch (Exception e) { return d; }
    }
}
