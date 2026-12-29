package dev.thortuner.rs;

import android.app.Activity;
import android.content.Context;
import android.content.SharedPreferences;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.hardware.display.DisplayManager;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.view.Display;
import android.view.Gravity;
import android.view.HapticFeedbackConstants;
import android.view.View;
import android.view.ViewGroup;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.Switch;
import android.widget.TextView;
import android.widget.Toast;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.UUID;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import org.json.JSONArray;
import org.json.JSONObject;

// Native 120 FPS OLED Thor Tuner UI (zero WebView, sub-ms Rust daemon over 127.0.0.1:47319).
public final class MainActivity extends Activity implements RemotePresentation.Host {
    private static final int BORDER = VoimaStyle.HAIRLINE;
    private static final int TXT = VoimaStyle.TXT;
    private static final int MUTED = VoimaStyle.MUTED;

    private int acc() { return ThemeAcc.accent(this); }
    private int onAcc() { return ThemeAcc.onAccent(); }

    private final Handler ui = new Handler(Looper.getMainLooper());
    private final ExecutorService io = Executors.newSingleThreadExecutor();
    private DaemonClient client;
    private String token;
    private volatile JSONObject lastStatus;
    private String curPage = "home";
    private String builtEngineMode = "thor";
    private String curLang = java.util.Locale.getDefault().getLanguage();
    private boolean resumed = false;
    private int dp = 3;

    private LinearLayout rootLayout, topBarLayout, sidebar;
    private ScrollView scroller;
    private LinearLayout contentBox;
    private TextView chipCpu, chipGpu, chipBat, chipEng, pageTitle, searchBtn, aynDot, aynTxt;
    private View aynChipView;
    private final Map<String, View> navRows = new LinkedHashMap<>();
    private final Map<String, VoimaStyle.NavIcon> navIcons = new LinkedHashMap<>();
    private final Map<String, TextView> navBtns = new LinkedHashMap<>();
    private RemotePresentation remote;

    // Live references updated on every 600ms tick without rebuilding Views
    private GaugeView gTemp, gGpu, gFan, gBat;
    private GaugeView.SparkView spTemp, spGpu;
    private GaugeView.LedPreviewView ledPreview;
    private VoimaStyle.FanCurveView fanCurve;
    private TextView tvClocks, tvMem, tvNet, tvBanner, tvGame, btnBootRs, btnBootLeg, btnTakeOver, btnCapReplay;
    private TextView btnAynFocus, btnAynVib, btnAynDp, btnHz60, btnHz120;
    private final Map<String, TextView> perfModeBtns = new LinkedHashMap<>();
    private final Map<String, Switch> switches = new LinkedHashMap<>();
    private final Map<String, TextView> stepLabels = new LinkedHashMap<>();
    private final Map<String, Map<String, TextView>> segGroups = new LinkedHashMap<>();
    private final Map<String, String> segSelected = new LinkedHashMap<>();
    private long lastCfgRev = -1;
    private JSONObject cachedCfg = null;
    private int lastAynMask = -1;
    private String lastPerfShown = "";
    private int lastHzShown = -1;
    private String lastBootShown = "";
    private int lastReplayShown = -1;
    private int lastAynChipState = -1;
    private int lastAynChipAcc = 0;
    private boolean wizardChecked = false;

    // 7 Voimathor-style primary tabs (secondary views nested cleanly via sub-pills)
    private static final String[][] NAV = {
        {"home", "Home"},
        {"display", "Display"},
        {"power", "Power"},
        {"capture", "Capture"},
        {"sleep", "Sleep"},
        {"lights", "Lights"},
        {"system", "System"}
    };
    private String displaySub = "display";
    private String powerSub = "perf";
    private String systemSub = "general";
    private String healthSubTab = "health";
    private int pageGen = 0;
    private boolean appJoinBri = false;
    private String appCrosshair = "off";

    private final Runnable pollTask = new Runnable() {
        @Override public void run() {
            if (!resumed) return;
            io.execute(() -> {
                String scmd = lastCfgRev >= 0 ? ("STATUS " + lastCfgRev) : "STATUS";
                JSONObject st = client.call(scmd);
                if (st != null && st.optBoolean("ok")) {
                    mergeCfgDelta(st);
                    lastStatus = st;
                    ui.post(() -> applyLive(st));
                }
            });
            ui.postDelayed(this, 600);
        }
    };

    private void mergeCfgDelta(JSONObject st) {
        if (st == null || !st.optBoolean("ok")) return;
        long rev = st.optLong("cfg_rev", -1);
        if (st.has("cfg")) {
            cachedCfg = st.optJSONObject("cfg");
            lastCfgRev = rev;
        } else if (cachedCfg != null) {
            try { st.put("cfg", cachedCfg); } catch (Throwable ignored) { }
        }
    }

    @Override
    public boolean dispatchKeyEvent(android.view.KeyEvent ev) {
        if (ev.getAction() == android.view.KeyEvent.ACTION_DOWN) {
            int kc = ev.getKeyCode();
            if (kc == android.view.KeyEvent.KEYCODE_BUTTON_L1 || kc == android.view.KeyEvent.KEYCODE_BUTTON_R1) {
                int dir = kc == android.view.KeyEvent.KEYCODE_BUTTON_R1 ? 1 : -1;
                String next = ThorCore.LOADED ? ThorCore.navStep(curPage, dir) : NAV[0][0];
                showPage(next);
                return true;
            }
            if (kc == android.view.KeyEvent.KEYCODE_BUTTON_B && !"home".equals(curPage)) {
                showPage("home");
                return true;
            }
        }
        return super.dispatchKeyEvent(ev);
    }

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        dp = Math.max(1, Math.round(getResources().getDisplayMetrics().density));
        ThemeAcc.init(this);
        SharedPreferences prefs = getSharedPreferences("rs_prefs", Context.MODE_PRIVATE);
        token = prefs.getString("token", null);
        if (token == null) {
            token = UUID.randomUUID().toString().replace("-", "");
            prefs.edit().putString("token", token).apply();
        }
        client = new DaemonClient(token);

        buildRootLayout();
        showPage("home");

        // Fast No-Magisk Rust daemon bootstrap (auto-upgrades daemon + dex helpers on version or APK update)
        long apkTs = 0;
        try {
            apkTs = getPackageManager().getPackageInfo(getPackageName(), 0).lastUpdateTime;
        } catch (Throwable ignored) { }
        final long curApkTs = apkTs;
        final boolean apkUpdated = curApkTs > 0 && prefs.getLong("installed_ts", 0) != curApkTs;
        io.execute(() -> {
            JSONObject ping = client.call("PING");
            boolean needStart = apkUpdated || ping == null || !ping.optBoolean("ok")
                    || !DaemonClient.EXPECTED_VER.equals(client.getServerVer());
            if (needStart) {
                client.close();
                String res = PServer.ensureDaemon(MainActivity.this, token);
                if (curApkTs > 0 && res != null && !res.startsWith("ERROR")) {
                    prefs.edit().putLong("installed_ts", curApkTs).apply();
                }
                for (int i = 0; i < 25; i++) {
                    if (client.connect() && DaemonClient.EXPECTED_VER.equals(client.getServerVer())) break;
                    client.close();
                    try { Thread.sleep(40); } catch (InterruptedException ignored) { }
                }
                JSONObject st = client.call("STATUS");
                if (st != null && st.optBoolean("ok")) {
                    lastStatus = st;
                    ui.post(() -> applyLive(st));
                } else {
                    final String err = res;
                    ui.post(() -> toast("Daemon bootstrap: " + err));
                }
            } else {
                JSONObject st = client.call("STATUS");
                if (st != null && st.optBoolean("ok")) {
                    lastStatus = st;
                    ui.post(() -> applyLive(st));
                }
            }
        });
    }

    @Override
    protected void onResume() {
        super.onResume();
        resumed = true;
        immersive();
        showRemote();
        ui.removeCallbacks(pollTask);
        ui.post(pollTask);
    }

    @Override
    protected void onPause() {
        super.onPause();
        resumed = false;
        ui.removeCallbacks(pollTask);
        hideRemote();
    }

    @Override
    protected void onDestroy() {
        hideRemote();
        io.shutdownNow();
        if (client != null) client.free();
        super.onDestroy();
    }

    @Override
    public void onWindowFocusChanged(boolean hasFocus) {
        super.onWindowFocusChanged(hasFocus);
        if (hasFocus) immersive();
    }

    @SuppressWarnings("deprecation")
    private void immersive() {
        getWindow().getDecorView().setSystemUiVisibility(
                View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
                        | View.SYSTEM_UI_FLAG_FULLSCREEN
                        | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                        | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
                        | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION
                        | View.SYSTEM_UI_FLAG_LAYOUT_STABLE);
    }

    private void showRemote() {
        if (remote != null) return;
        try {
            DisplayManager dm = (DisplayManager) getSystemService(DISPLAY_SERVICE);
            Display[] ds = dm.getDisplays(DisplayManager.DISPLAY_CATEGORY_PRESENTATION);
            if (ds != null && ds.length > 0) {
                remote = new RemotePresentation(this, ds[0], this);
                remote.show();
                remote.setSelectedPage(curPage);
                if (lastStatus != null) remote.update(lastStatus);
                if (sidebar != null) sidebar.setVisibility(View.GONE);
            }
        } catch (Throwable ignored) {
            remote = null;
        }
    }

    private void hideRemote() {
        try { if (remote != null) remote.dismiss(); } catch (Throwable ignored) { }
        remote = null;
        if (sidebar != null) sidebar.setVisibility(View.VISIBLE);
    }

    private void buildRootLayout() {
        LinearLayout root = new LinearLayout(this);
        rootLayout = root;
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackgroundColor(VoimaStyle.BG);
        root.setDefaultFocusHighlightEnabled(false);

        // Minimal Voimathor top bar (clean title left, soft borderless chips right)
        LinearLayout top = new LinearLayout(this);
        topBarLayout = top;
        top.setOrientation(LinearLayout.HORIZONTAL);
        top.setGravity(Gravity.CENTER_VERTICAL);
        top.setPadding(18 * dp, 10 * dp, 18 * dp, 8 * dp);
        top.setBackgroundColor(VoimaStyle.RAIL);

        pageTitle = text("Thor Tuner RS", 17.5f, TXT, true);
        top.addView(pageTitle, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));

        chipCpu = chip("CPU -°C");
        chipGpu = chip("GPU -°C");
        chipBat = chip("Bat -%");
        chipEng = chip("Rust...");
        for (TextView c : new TextView[]{chipCpu, chipGpu, chipBat, chipEng}) {
            LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
            lp.leftMargin = 6 * dp;
            top.addView(c, lp);
        }

        searchBtn = button("Search", VoimaStyle.CHIP, TXT, v -> openSearchDialog());
        searchBtn.setPadding(12 * dp, 6 * dp, 12 * dp, 6 * dp);
        searchBtn.setBackground(VoimaStyle.card(VoimaStyle.CHIP, 16 * dp));
        LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        rlp.leftMargin = 8 * dp;
        top.addView(searchBtn, rlp);

        // Tiny ALWAYS-visible AYN toggle pill (top bar so it never vanishes when Display 4 hides sidebar)
        LinearLayout aynChip = new LinearLayout(this);
        aynChip.setOrientation(LinearLayout.HORIZONTAL);
        aynChip.setGravity(Gravity.CENTER);
        aynChip.setPadding(10 * dp, 6 * dp, 10 * dp, 6 * dp);
        aynChip.setBackground(VoimaStyle.card(VoimaStyle.CHIP, 999 * dp));
        aynChip.setDefaultFocusHighlightEnabled(false);
        aynDot = text("●", 9, 0xFF555564, true);
        aynTxt = text(" AYN", 11.5f, MUTED, true);
        aynChip.addView(aynDot);
        aynChip.addView(aynTxt);
        aynChip.setOnClickListener(v -> {
            v.performHapticFeedback(HapticFeedbackConstants.VIRTUAL_KEY);
            boolean nextAyn = !isAynMode();
            runCmd("SET_ENGINE_PRESET " + (nextAyn ? "ayn" : "thor"),
                    nextAyn ? "AYN Thor options enabled" : "Thor Tuner RS default active");
        });
        LinearLayout.LayoutParams alp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        alp.leftMargin = 8 * dp;
        top.addView(aynChip, alp);
        aynChipView = aynChip;

        root.addView(top);

        // Body: Voimathor calm left rail (7 icon tabs + tiny optional AYN toggle pill) + airy content pane
        LinearLayout body = new LinearLayout(this);
        body.setOrientation(LinearLayout.HORIZONTAL);

        sidebar = new LinearLayout(this);
        sidebar.setOrientation(LinearLayout.VERTICAL);
        sidebar.setBackgroundColor(VoimaStyle.RAIL);
        sidebar.setPadding(10 * dp, 6 * dp, 10 * dp, 10 * dp);
        for (String[] item : NAV) {
            final String id = item[0];
            LinearLayout row = new LinearLayout(this);
            row.setOrientation(LinearLayout.HORIZONTAL);
            row.setGravity(Gravity.CENTER_VERTICAL);
            row.setPadding(12 * dp, 10 * dp, 12 * dp, 10 * dp);
            row.setFocusable(true);
            row.setDefaultFocusHighlightEnabled(false);

            VoimaStyle.NavIcon ic = new VoimaStyle.NavIcon(this, id);
            LinearLayout.LayoutParams ilp = new LinearLayout.LayoutParams(18 * dp, 18 * dp);
            ilp.rightMargin = 10 * dp;
            row.addView(ic, ilp);

            TextView nb = text(I18n.tr(item[1]), 13.5f, VoimaStyle.SUB, true);
            nb.setSingleLine(true);
            row.addView(nb);

            row.setOnClickListener(v -> {
                v.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP);
                showPage(id);
            });
            LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
            lp.bottomMargin = 4 * dp;
            sidebar.addView(row, lp);
            navRows.put(id, row);
            navIcons.put(id, ic);
            navBtns.put(id, nb);
        }

        body.addView(sidebar, new LinearLayout.LayoutParams(164 * dp, ViewGroup.LayoutParams.MATCH_PARENT));

        scroller = new ScrollView(this);
        scroller.setFillViewport(true);
        scroller.setVerticalScrollBarEnabled(false);
        scroller.setDefaultFocusHighlightEnabled(false);
        contentBox = new LinearLayout(this);
        contentBox.setOrientation(LinearLayout.VERTICAL);
        contentBox.setPadding(16 * dp, 10 * dp, 18 * dp, 24 * dp);
        contentBox.setDefaultFocusHighlightEnabled(false);
        scroller.addView(contentBox);
        body.addView(scroller, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.MATCH_PARENT, 1f));

        root.addView(body, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f));
        setContentView(root);
    }

    public void onThemeAccentChanged() {
        if (rootLayout != null) rootLayout.setBackgroundColor(VoimaStyle.BG);
        if (topBarLayout != null) topBarLayout.setBackgroundColor(VoimaStyle.RAIL);
        if (sidebar != null) sidebar.setBackgroundColor(VoimaStyle.RAIL);
        for (TextView ch : new TextView[]{chipCpu, chipGpu, chipBat, chipEng}) {
            if (ch != null) ch.setBackground(VoimaStyle.card(VoimaStyle.CHIP, 16 * dp));
        }
        if (searchBtn != null) {
            searchBtn.setBackground(VoimaStyle.card(VoimaStyle.CHIP, 16 * dp));
            searchBtn.setTextColor(TXT);
        }
        lastAynChipAcc = 0;
        syncAynChip(isAynMode());
        if (remote != null) remote.onThemeChanged();
        showPage(curPage);
    }

    private void syncAynChip(boolean ayn) {
        if (aynDot == null || aynTxt == null || aynChipView == null) return;
        int state = ayn ? 1 : 0;
        int curAcc = acc();
        if (state == lastAynChipState && curAcc == lastAynChipAcc) return;
        lastAynChipState = state;
        lastAynChipAcc = curAcc;
        aynChipView.setBackground(VoimaStyle.card(ayn ? VoimaStyle.tintBg(VoimaStyle.CARD, curAcc, 0.24f) : VoimaStyle.CHIP, 999 * dp));
        aynDot.setTextColor(ayn ? curAcc : 0xFF555564);
        aynTxt.setTextColor(ayn ? curAcc : MUTED);
    }

    private void addSubPills(String[][] items, String active, java.util.function.Consumer<String> onPick) {
        LinearLayout bar = new LinearLayout(this);
        bar.setOrientation(LinearLayout.HORIZONTAL);
        bar.setPadding(4 * dp, 4 * dp, 4 * dp, 4 * dp);
        bar.setBackground(VoimaStyle.card(VoimaStyle.CARD, 18 * dp));
        for (int i = 0; i < items.length; i++) {
            final String sid = items[i][0];
            boolean on = sid.equals(active);
            TextView b = text(items[i][1], 12.5f, on ? onAcc() : VoimaStyle.SUB, true);
            b.setGravity(Gravity.CENTER);
            b.setPadding(10 * dp, 8 * dp, 10 * dp, 8 * dp);
            b.setBackground(VoimaStyle.card(on ? acc() : 0x00000000, 14 * dp));
            b.setDefaultFocusHighlightEnabled(false);
            b.setOnClickListener(v -> {
                v.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP);
                onPick.accept(sid);
            });
            bar.addView(b, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
        }
        LinearLayout.LayoutParams blp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        blp.bottomMargin = 12 * dp;
        contentBox.addView(bar, blp);
    }

    private void showPage(String id) {
        switch (id) {
            case "bottom": displaySub = "display"; id = "display"; break;
            case "controls": displaySub = "controls"; id = "display"; break;
            case "perf": powerSub = "perf"; id = "power"; break;
            case "history": powerSub = "history"; id = "power"; break;
            case "gallery": id = "capture"; break;
            case "audio": systemSub = "audio"; id = "system"; break;
            case "net": systemSub = "net"; id = "system"; break;
            case "apps": systemSub = "apps"; id = "system"; break;
            case "frosty": systemSub = "frosty"; id = "system"; break;
            case "health": systemSub = "health"; healthSubTab = "health"; id = "system"; break;
            case "logs": systemSub = "health"; healthSubTab = "logs"; id = "system"; break;
        }
        curPage = id;
        builtEngineMode = isAynMode() ? "ayn" : "thor";
        pageGen++;
        int curAcc = acc();
        int activeBg = VoimaStyle.tintBg(VoimaStyle.CARD, curAcc, 0.22f);
        for (Map.Entry<String, View> e : navRows.entrySet()) {
            boolean on = e.getKey().equals(id);
            e.getValue().setBackground(VoimaStyle.card(on ? activeBg : 0x00000000, 18 * dp));
            VoimaStyle.NavIcon ic = navIcons.get(e.getKey());
            if (ic != null) ic.setColor(on ? curAcc : MUTED);
            TextView lbl = navBtns.get(e.getKey());
            if (lbl != null) lbl.setTextColor(on ? TXT : VoimaStyle.SUB);
        }
        syncAynChip(isAynMode());
        if (remote != null) remote.setSelectedPage(id);
        for (String[] n : NAV) if (n[0].equals(id)) pageTitle.setText(I18n.tr(n[1]));

        switches.clear();
        stepLabels.clear();
        segGroups.clear();
        segSelected.clear();
        perfModeBtns.clear();
        gTemp = gGpu = gFan = gBat = null;
        spTemp = spGpu = null;
        ledPreview = null;
        fanCurve = null;
        tvClocks = tvMem = tvNet = tvBanner = tvGame = null;
        btnBootRs = btnBootLeg = btnTakeOver = btnCapReplay = null;
        btnAynFocus = btnAynVib = btnAynDp = btnHz60 = btnHz120 = null;
        lastAynMask = -1;
        lastPerfShown = "";
        lastHzShown = -1;
        lastBootShown = "";
        lastReplayShown = -1;
        contentBox.removeAllViews();
        if (scroller != null) scroller.scrollTo(0, 0);

        PagesExt.Refresh ref = new PagesExt.Refresh() {
            @Override public void reload(String page) { showPage(page); }
            @Override public void sendCfg(String key, String val) { setKey(key, val); }
        };
        switch (id) {
            case "home": buildHome(); break;
            case "display":
                addSubPills(new String[][]{{"display", "Screens"}, {"controls", "Controls"}}, displaySub, s -> {
                    displaySub = s; showPage("display");
                });
                if ("controls".equals(displaySub)) buildControls();
                else buildDisplay();
                break;
            case "power":
                addSubPills(new String[][]{{"perf", "Performance"}, {"history", "History"}}, powerSub, s -> {
                    powerSub = s; showPage("power");
                });
                if ("history".equals(powerSub)) buildHistory();
                else buildPerf();
                break;
            case "capture": {
                LinearLayout cap = card("Instant Replay (RAM Ring)");
                LinearLayout crow = new LinearLayout(this);
                crow.setOrientation(LinearLayout.HORIZONTAL);
                boolean repOn = lastStatus != null && lastStatus.optBoolean("replay", false);
                final int genCap = pageGen;
                Runnable reloadCap = () -> {
                    if (genCap == pageGen && "capture".equals(curPage)) showPage("capture");
                };
                btnCapReplay = button(repOn ? "Replay: On" : "Replay", repOn ? acc() : VoimaStyle.CHIP, repOn ? onAcc() : TXT, v -> {
                    boolean on = lastStatus != null && lastStatus.optBoolean("replay", false);
                    runCmd("SET_REPLAY " + (on ? "off" : "on"), null);
                });
                TextView bSave = button("Save Clip", VoimaStyle.CHIP, TXT, v -> runCmdAnd("SAVE_CLIP", null, reloadCap));
                TextView bShot = button("Screenshot", VoimaStyle.CHIP, TXT, v -> runCmdAnd("SCREENSHOT", null, reloadCap));
                for (int i = 0; i < 3; i++) {
                    TextView b = i == 0 ? btnCapReplay : (i == 1 ? bSave : bShot);
                    LinearLayout.LayoutParams blp = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
                    if (i > 0) blp.leftMargin = 8 * dp;
                    crow.addView(b, blp);
                }
                cap.addView(crow);
                addSwitch(cap, "replay_games_only", "Replay (Games Only)",
                        "Auto-arm in-RAM instant replay ring only while a game is running");
                contentBox.addView(cap);
                PagesExt.buildGallery(this, contentBox, client, io, ui, dp, ref);
                break;
            }
            case "sleep": buildSleep(); break;
            case "lights": buildLights(); break;
            case "system":
                addSubPills(new String[][]{
                    {"general", "General"}, {"audio", "Audio"}, {"net", "Network"},
                    {"apps", "Apps"}, {"frosty", "Frosty"}, {"health", "Health"}
                }, systemSub, s -> {
                    systemSub = s; showPage("system");
                });
                if ("audio".equals(systemSub)) buildAudio();
                else if ("net".equals(systemSub)) buildNet();
                else if ("apps".equals(systemSub)) PagesExt.buildApps(this, contentBox, client, io, ui, dp, ref);
                else if ("frosty".equals(systemSub)) PagesExt.buildFrosty(this, contentBox, client, io, ui, dp, ref);
                else if ("health".equals(systemSub)) buildHealthHub();
                else PagesExt.buildSystem(this, contentBox, client, io, ui, dp, lastStatus, ref);
                break;
        }
        if (lastStatus != null) applyLive(lastStatus);
    }

    private boolean isAynMode() {
        return lastStatus != null
                && lastStatus.optJSONObject("cfg") != null
                && "ayn".equals(lastStatus.optJSONObject("cfg").optString("engine_mode", "thor"));
    }

    private LinearLayout buildProfileHintCard(String msg) {
        LinearLayout hc = card(null);
        LinearLayout row = new LinearLayout(this);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.addView(text(msg, 12, MUTED, false), new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
        TextView b = button("Switch to Thor Tuner", acc(), onAcc(),
                v -> runCmd("SET_ENGINE_PRESET thor", "Profile: Thor Tuner (saved settings restored)"));
        LinearLayout.LayoutParams blp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        blp.leftMargin = 8 * dp;
        row.addView(b, blp);
        hc.addView(row);
        return hc;
    }

    private void addPerfModeRow(LinearLayout parent, String[][] rowSpec, final Map<String, TextView> pmBtns, String curPm) {
        LinearLayout r = new LinearLayout(this);
        r.setOrientation(LinearLayout.HORIZONTAL);
        LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        rlp.topMargin = 6 * dp;
        for (int i = 0; i < rowSpec.length; i++) {
            final String val = rowSpec[i][0];
            boolean on = val.equals(curPm);
            TextView b = button(rowSpec[i][1], on ? acc() : 0xFF16161D, on ? onAcc() : TXT, v -> {
                for (Map.Entry<String, TextView> e : pmBtns.entrySet()) {
                    boolean sel = e.getKey().equals(val);
                    e.getValue().setBackground(pill(sel ? acc() : 0xFF16161D, sel ? acc() : 0xFF282834, 8 * dp));
                    e.getValue().setTextColor(sel ? onAcc() : TXT);
                }
                runCmd("SET_PERF " + val, null);
            });
            LinearLayout.LayoutParams blp = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
            if (i > 0) blp.leftMargin = 6 * dp;
            r.addView(b, blp);
            pmBtns.put(val, b);
        }
        parent.addView(r, rlp);
    }

    private void buildHome() {
        boolean ayn = isAynMode();
        builtEngineMode = ayn ? "ayn" : "thor";

        // Optional AYN Stock controls only appear when user enables the tiny AYN mode toggle
        if (ayn) {
            LinearLayout aynCard = card("AYN Thor Stock Controls");
            String curPm = lastStatus != null ? lastStatus.optString("perf_mode", "standard") : "standard";
            addPerfModeRow(aynCard, new String[][]{{"standard", "AYN Standard"}, {"performance", "AYN Performance"}, {"high", "AYN High Perf"}}, perfModeBtns, curPm);

            addSeg(aynCard, "fan_profile", "Fan Profile", "Native AYN hardware fan control",
                    new String[]{"off", "quiet", "balanced", "cool", "max"},
                    new String[]{"Off", "Quiet", "Smart", "Sport", "Max"});

            LinearLayout qRow = new LinearLayout(this);
            qRow.setOrientation(LinearLayout.HORIZONTAL);
            LinearLayout.LayoutParams qlp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
            qlp.topMargin = 10 * dp;
            int flMode = lastStatus != null ? lastStatus.optInt("focus_lock_mode", 0) : 0;
            String flTxt = flMode == 1 ? "Focus: Top" : (flMode == 2 ? "Focus: Bottom" : "Focus: Auto");
            boolean vibOn = lastStatus == null || lastStatus.optBoolean("vib_on", true);
            boolean dpOn = lastStatus != null && lastStatus.optBoolean("direct_power", false);
            btnAynFocus = button(flTxt, flMode != 0 ? acc() : VoimaStyle.CHIP, flMode != 0 ? onAcc() : TXT, v -> runCmd("TOGGLE_FOCUS_LOCK", null));
            btnAynVib = button("Vibration", vibOn ? acc() : VoimaStyle.CHIP, vibOn ? onAcc() : TXT, v -> runCmd("TOGGLE_VIB", null));
            btnAynDp = button("Direct Power", dpOn ? acc() : VoimaStyle.CHIP, dpOn ? onAcc() : TXT, v -> runCmd("TOGGLE_DIRECT_PWR", null));
            for (int i = 0; i < 3; i++) {
                TextView tb = i == 0 ? btnAynFocus : (i == 1 ? btnAynVib : btnAynDp);
                LinearLayout.LayoutParams tblp = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
                if (i > 0) tblp.leftMargin = 8 * dp;
                qRow.addView(tb, tblp);
            }
            aynCard.addView(qRow, qlp);
            contentBox.addView(aynCard);
        } else {
            LinearLayout ban = card(null);
            LinearLayout brow = new LinearLayout(this);
            brow.setOrientation(LinearLayout.HORIZONTAL);
            brow.setGravity(Gravity.CENTER_VERTICAL);
            tvBanner = text("Connecting to Rust daemon...", 12.5f, VoimaStyle.SUB, false);
            brow.addView(tvBanner, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
            btnBootRs = button("Auto: RS", VoimaStyle.CHIP, TXT, v -> runCmd("SET_BOOT rs", null));
            btnBootLeg = button("Classic", VoimaStyle.CHIP, TXT, v -> runCmd("SET_BOOT legacy", null));
            LinearLayout.LayoutParams b1lp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
            b1lp.rightMargin = 6 * dp;
            brow.addView(btnBootRs, b1lp);
            LinearLayout.LayoutParams b2lp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
            b2lp.rightMargin = 6 * dp;
            brow.addView(btnBootLeg, b2lp);
            btnTakeOver = button("Take Over Engine", acc(), onAcc(), v -> runCmd("TAKEOVER", "Rust engine now owns fan, LEDs & thermal"));
            boolean initEx = lastStatus != null && lastStatus.optBoolean("exclusive", false);
            boolean initLeg = lastStatus != null && lastStatus.optBoolean("legacy_thorgov", false);
            btnTakeOver.setVisibility(initEx && !initLeg ? View.GONE : View.VISIBLE);
            brow.addView(btnTakeOver);
            ban.addView(brow);
            contentBox.addView(ban);
        }

        // Voimathor "Now" summary + sparklines (single unified card — zero duplicate gauges)
        LinearLayout gCard = card("Now");
        LinearLayout gRow = new LinearLayout(this);
        gRow.setOrientation(LinearLayout.HORIZONTAL);
        gTemp = new GaugeView(this, I18n.tr("Temperature"));
        gGpu  = new GaugeView(this, I18n.tr("GPU Clock"));
        gFan  = new GaugeView(this, I18n.tr("Fan Speed"));
        gBat  = new GaugeView(this, I18n.tr("Battery"));
        for (GaugeView g : new GaugeView[]{gTemp, gGpu, gFan, gBat}) {
            gRow.addView(g, new LinearLayout.LayoutParams(0, 140 * dp, 1f));
        }
        gCard.addView(gRow);

        // Sparklines
        LinearLayout spRow = new LinearLayout(this);
        spRow.setOrientation(LinearLayout.HORIZONTAL);
        LinearLayout.LayoutParams splp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        splp.topMargin = 10 * dp;
        spTemp = new GaugeView.SparkView(this, 30f, 88f, acc());
        spGpu  = new GaugeView.SparkView(this, 100f, 700f, 0xFF34D399);
        spRow.addView(labeledBox("Temp trend (°C)", spTemp, 68 * dp), new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
        LinearLayout gBox = labeledBox("GPU trend (MHz)", spGpu, 68 * dp);
        LinearLayout.LayoutParams glp = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
        glp.leftMargin = 12 * dp;
        spRow.addView(gBox, glp);
        gCard.addView(spRow, splp);
        contentBox.addView(gCard);

        // Live clocks & memory card
        LinearLayout sCard = card("Hardware Right Now");
        tvGame = text("Game: Idle — launch a game to track FPS & Autopilot", 13, acc(), true);
        tvGame.setPadding(0, 0, 0, 4 * dp);
        tvClocks = text("CPU/GPU/DDR: -", 13, TXT, false);
        tvMem = text("RAM/PSI: -", 13, MUTED, false);
        tvNet = text("Network/Storage: -", 13, MUTED, false);
        sCard.addView(tvGame);
        sCard.addView(tvClocks);
        sCard.addView(tvMem);
        sCard.addView(tvNet);
        contentBox.addView(sCard);

        // Quick actions
        LinearLayout aCard = card("Quick Actions");
        LinearLayout aRow = new LinearLayout(this);
        aRow.setOrientation(LinearLayout.HORIZONTAL);
        String[][] acts = {
            {"Flush RAM", "ACTION ramboost"},
            {"Clean Cache", "ACTION clean"},
            {"TRIM Storage", "ACTION trim"},
            {"Compile Apps", "ACTION dexopt"},
            {"Unforce Doze", "ACTION unforce_doze"}
        };
        for (int i = 0; i < acts.length; i++) {
            final String cmd = acts[i][1];
            TextView b = button(acts[i][0], 0xFF181820, TXT, v -> runCmd(cmd, null));
            LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
            if (i > 0) lp.leftMargin = 8 * dp;
            aRow.addView(b, lp);
        }
        aCard.addView(aRow);
        contentBox.addView(aCard);
    }

    private void buildPerf() {
        boolean ayn = isAynMode();
        builtEngineMode = ayn ? "ayn" : "thor";

        if (ayn) {
            contentBox.addView(buildProfileHintCard("AYN Thor Stock profile active · Autopilot, Rust PWM & learned clocks stay saved under Thor Tuner."));
            LinearLayout c0 = card("AYN Thor Performance Mode");
            String curPm = lastStatus != null ? lastStatus.optString("perf_mode", "standard") : "standard";
            addPerfModeRow(c0, new String[][]{{"standard", "AYN Standard"}, {"performance", "AYN Performance"}, {"high", "AYN High Perf"}}, perfModeBtns, curPm);
            contentBox.addView(c0);

            LinearLayout c1 = card("AYN Hardware Fan");
            addSeg(c1, "fan_profile", "Fan Profile", "Native AYN hardware fan control",
                    new String[]{"off", "quiet", "balanced", "cool", "max"},
                    new String[]{"Off", "Quiet", "Smart", "Sport", "Max"});
            contentBox.addView(c1);

            LinearLayout c2 = card("AYN Refresh Rate");
            LinearLayout hzRow = new LinearLayout(this);
            hzRow.setOrientation(LinearLayout.HORIZONTAL);
            int curHz = lastStatus != null ? lastStatus.optInt("hz", 120) : 120;
            btnHz60 = button("60 Hz", curHz <= 60 ? acc() : 0xFF16161D, curHz <= 60 ? onAcc() : TXT, v -> {
                btnHz60.setBackground(pill(acc(), acc(), 8 * dp));
                btnHz60.setTextColor(onAcc());
                btnHz120.setBackground(pill(0xFF16161D, 0xFF282834, 8 * dp));
                btnHz120.setTextColor(TXT);
                lastHzShown = 60;
                runCmd("SET_HZ 60", null);
            });
            btnHz120 = button("120 Hz", curHz > 60 ? acc() : 0xFF16161D, curHz > 60 ? onAcc() : TXT, v -> {
                btnHz120.setBackground(pill(acc(), acc(), 8 * dp));
                btnHz120.setTextColor(onAcc());
                btnHz60.setBackground(pill(0xFF16161D, 0xFF282834, 8 * dp));
                btnHz60.setTextColor(TXT);
                lastHzShown = 120;
                runCmd("SET_HZ 120", null);
            });
            LinearLayout.LayoutParams hlp1 = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
            LinearLayout.LayoutParams hlp2 = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
            hlp2.leftMargin = 8 * dp;
            hzRow.addView(btnHz60, hlp1);
            hzRow.addView(btnHz120, hlp2);
            c2.addView(hzRow);
            contentBox.addView(c2);
            return;
        }

        LinearLayout c0 = card("Performance Mode");
        String curPm = lastStatus != null ? lastStatus.optString("perf_mode", "auto") : "auto";
        addPerfModeRow(c0, new String[][]{{"auto", "Auto"}, {"cool", "Cool"}, {"max", "Max"}}, perfModeBtns, curPm);
        contentBox.addView(c0);

        LinearLayout c1 = card("Fan & Thermal Guard");
        fanCurve = new VoimaStyle.FanCurveView(this);
        LinearLayout.LayoutParams fclp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 138 * dp);
        fclp.bottomMargin = 10 * dp;
        c1.addView(fanCurve, fclp);
        addSwitch(c1, "gov", "Autopilot & Thermal Guard", "Keeps clocks under temperature limit");
        addSwitch(c1, "gov_fan", "Auto Fan PWM", "Smooth Rust PWM curve (fan_mode=6)");
        addSeg(c1, "fan_profile", "Fan Profile", "Off / Quiet / Balanced / Cool / Max (thermal emergency ramp always active)",
                new String[]{"off", "quiet", "balanced", "cool", "max"},
                new String[]{"Off", "Quiet", "Balanced", "Cool", "Max"});
        addStepper(c1, "temp_limit", "Temperature Limit (°C)", "Hard ceiling (60–85°C)", 60, 85, 1);
        contentBox.addView(c1);

        LinearLayout c2 = card("CPU, Memory & Launch");
        addSwitch(c2, "launch_boost", "Fast App Launches", "Full speed while apps/games load");
        addSwitch(c2, "core_park", "Core Parking", "Park idle CPU cores during light games");
        addSwitch(c2, "game_prio", "Game Priority", "Deprioritize background apps in games");
        addSwitch(c2, "mem_tune", "MGLRU & Swap Tune", "Multi-gen LRU + page-cluster=0");
        addSwitch(c2, "ram_boost", "RAM Boost", "Reclaim page cache before heavy games");
        addSwitch(c2, "gov_floor", "Clock Floor", "Hold busy cores above idle between frames");
        contentBox.addView(c2);

        buildLearnedCard();
    }

    private void buildLearnedCard() {
        LinearLayout c = card(null);
        LinearLayout hdr = new LinearLayout(this);
        hdr.setOrientation(LinearLayout.HORIZONTAL);
        hdr.setGravity(Gravity.CENTER_VERTICAL);
        hdr.setPadding(0, 0, 0, 8 * dp);
        hdr.addView(text("Learned Per Game", 15, acc(), true), new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
        hdr.addView(button("Reset Learned", 0xFF1A1A24, TXT, v -> {
            runCmd("RELEARN", "Learned clocks reset");
            final int gen = pageGen;
            ui.postDelayed(() -> { if (gen == pageGen) showPage("perf"); }, 350);
        }));
        c.addView(hdr);

        TextView loading = text("Loading learned profiles...", 12, MUTED, false);
        c.addView(loading);
        contentBox.addView(c);

        final int genL = pageGen;
        io.execute(() -> {
            JSONObject r = client.call("LEARNED");
            ui.post(() -> {
                if (genL != pageGen) return;
                c.removeView(loading);
                JSONArray items = r != null ? r.optJSONArray("items") : null;
                if (items == null || items.length() == 0) {
                    c.addView(text("No learned games yet. Play a game for 20s+ with Autopilot active.", 13, MUTED, false));
                    return;
                }
                for (int i = 0; i < items.length(); i++) {
                    JSONObject it = items.optJSONObject(i);
                    if (it == null) continue;
                    LinearLayout row = new LinearLayout(this);
                    row.setOrientation(LinearLayout.HORIZONTAL);
                    row.setGravity(Gravity.CENTER_VERTICAL);
                    row.setPadding(0, 6 * dp, 0, 6 * dp);

                    LinearLayout left = new LinearLayout(this);
                    left.setOrientation(LinearLayout.VERTICAL);
                    left.addView(text(it.optString("name", it.optString("key")), 14, TXT, true));
                    JSONArray cm = it.optJSONArray("cpu_mhz");
                    String cpus = cm != null ? cm.optInt(0) + "/" + cm.optInt(1) + "/" + cm.optInt(2) + " MHz" : "-";
                    left.addView(text(it.optInt("hz", 120) + " Hz · CPU " + cpus + " · GPU " + it.optInt("gpu_mhz", 0) + " MHz", 12, MUTED, false));
                    row.addView(left, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));

                    String bnd = it.optString("bound", "");
                    if (!bnd.isEmpty()) {
                        int bcol = "GPU".equalsIgnoreCase(bnd) ? acc() : ("CPU".equalsIgnoreCase(bnd) ? 0xFF22C7E6 : 0xFFFF5A4F);
                        TextView badge = chip(I18n.boundLabel(bnd));
                        badge.setTextColor(bcol);
                        row.addView(badge);
                    }
                    c.addView(row);
                }
            });
        });
    }

    private void buildHistory() {
        LinearLayout c = card("Session History");
        TextView loading = text("Loading recorded sessions...", 13, MUTED, false);
        c.addView(loading);
        contentBox.addView(c);

        final int genH = pageGen;
        io.execute(() -> {
            JSONObject r = client.call("HISTORY");
            ui.post(() -> {
                if (genH != pageGen) return;
                c.removeView(loading);
                JSONArray list = r != null ? r.optJSONArray("sessions") : null;
                if (list == null || list.length() == 0) {
                    c.addView(text("No game sessions recorded yet. Sessions >= 10s appear here automatically.", 13, MUTED, false));
                    return;
                }
                for (int i = 0; i < list.length(); i++) {
                    JSONObject s = list.optJSONObject(i);
                    if (s == null) continue;
                    LinearLayout item = new LinearLayout(this);
                    item.setOrientation(LinearLayout.VERTICAL);
                    item.setBackground(pill(0xFF13131A, 0xFF262634, 12 * dp));
                    item.setPadding(12 * dp, 10 * dp, 12 * dp, 10 * dp);
                    LinearLayout.LayoutParams ilp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
                    ilp.bottomMargin = 8 * dp;

                    LinearLayout top = new LinearLayout(this);
                    top.setOrientation(LinearLayout.HORIZONTAL);
                    top.setGravity(Gravity.CENTER_VERTICAL);
                    top.addView(text(s.optString("name", s.optString("pkg")), 14, TXT, true),
                            new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
                    long dur = s.optLong("dur", 0);
                    String durStr = dur >= 60 ? (dur / 60) + "m " + (dur % 60) + "s" : dur + "s";
                    top.addView(text(durStr + " · " + s.optInt("hz", 120) + " Hz", 12, MUTED, true));
                    item.addView(top);

                    double avg = s.optDouble("avg_fps", 0);
                    double l1 = s.optDouble("low1", 0);
                    double l01 = s.optDouble("low01", 0);
                    int hz = Math.max(30, s.optInt("hz", 60));
                    int fpsCol = avg >= hz * 0.9 ? 0xFF34D399 : (avg >= hz * 0.65 ? 0xFFFF9F0A : 0xFFFF5A4F);

                    TextView fpsLine = text(String.format(I18n.isEs()
                            ? "Media %.1f fps  ·  1%% low %.1f  ·  0.1%% low %.1f"
                            : "Avg %.1f fps  ·  1%% low %.1f  ·  0.1%% low %.1f", avg, l1, l01), 13, fpsCol, true);
                    fpsLine.setPadding(0, 4 * dp, 0, 2 * dp);
                    item.addView(fpsLine);

                    String stats = String.format(I18n.isEs()
                            ? "Temp %d°C media / %d°C máx  ·  %.1f W  ·  Bat %d%% → %d%%  ·  %d frames"
                            : "Temp %d°C avg / %d°C max  ·  %.1f W  ·  Bat %d%% → %d%%  ·  %d frames",
                            s.optInt("avg_t", 0), s.optInt("max_t", 0), s.optDouble("avg_w", 0.0),
                            s.optInt("batt0", 0), s.optInt("batt1", 0), s.optLong("frames", 0));
                    item.addView(text(stats, 12, MUTED, false));
                    item.addView(text("Tap a session to view FPS / Temp / Power chart", 11, acc(), false));
                    final String sid = s.optString("id", "");
                    final String sname = s.optString("name", s.optString("pkg"));
                    item.setOnClickListener(v -> openSessionChart(sid, sname));
                    c.addView(item, ilp);
                }
            });
        });
    }

    private void buildDisplay() {
        boolean ayn = isAynMode();
        builtEngineMode = ayn ? "ayn" : "thor";
        if (ayn) {
            contentBox.addView(buildProfileHintCard("AYN Thor Stock profile active · RGB Stick Lights, Filters & Auto Hz stay saved under Thor Tuner."));
        }
        // Card 1: Top & Bottom Screen Brightness + Safe Screen Blanking + Refresh Rate
        LinearLayout c0 = card("Screen Brightness & Blanking");
        int curTop = lastStatus != null ? lastStatus.optInt("bri_top", 50) : 50;
        int curBot = lastStatus != null ? lastStatus.optInt("bri_bot", 50) : 50;

        LinearLayout hTop = new LinearLayout(this);
        hTop.setOrientation(LinearLayout.HORIZONTAL);
        hTop.setGravity(Gravity.CENTER_VERTICAL);
        hTop.addView(text("Top screen", 14, TXT, true), new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
        TextView lblTop = text(curTop + "%", 13, acc(), true);
        lblTop.setPadding(0, 0, 8 * dp, 0);
        hTop.addView(lblTop);
        TextView btnJoin = button("Join", appJoinBri ? acc() : 0xFF16161D, appJoinBri ? onAcc() : TXT, null);
        hTop.addView(btnJoin);
        c0.addView(hTop);

        android.widget.SeekBar sbTop = new android.widget.SeekBar(this);
        android.widget.SeekBar sbBot = new android.widget.SeekBar(this);
        TextView lblBot = text(curBot + "%", 13, acc(), true);
        final long[] lastEmit = {0L};

        btnJoin.setOnClickListener(v -> {
            appJoinBri = !appJoinBri;
            btnJoin.setBackground(pill(appJoinBri ? acc() : 0xFF16161D, 0xFF2E2E3B, 10 * dp));
            btnJoin.setTextColor(appJoinBri ? onAcc() : TXT);
        });

        sbTop.setMax(100);
        sbTop.setProgress(curTop);
        sbTop.getProgressDrawable().setColorFilter(new android.graphics.BlendModeColorFilter(acc(), android.graphics.BlendMode.SRC_IN));
        sbTop.setOnSeekBarChangeListener(new android.widget.SeekBar.OnSeekBarChangeListener() {
            @Override public void onProgressChanged(android.widget.SeekBar s, int p, boolean u) {
                if (!u) return;
                lblTop.setText(p + "%");
                if (appJoinBri) { sbBot.setProgress(p); lblBot.setText(p + "%"); }
                long now = android.os.SystemClock.uptimeMillis();
                if (now - lastEmit[0] >= 120) {
                    lastEmit[0] = now;
                    io.execute(() -> client.call((appJoinBri ? "SET_BRI both " : "SET_BRI top ") + p));
                }
            }
            @Override public void onStartTrackingTouch(android.widget.SeekBar s) { }
            @Override public void onStopTrackingTouch(android.widget.SeekBar s) {
                int p = s.getProgress();
                io.execute(() -> client.call((appJoinBri ? "SET_BRI both " : "SET_BRI top ") + p));
            }
        });
        c0.addView(sbTop);

        LinearLayout hBot = new LinearLayout(this);
        hBot.setOrientation(LinearLayout.HORIZONTAL);
        hBot.setPadding(0, 8 * dp, 0, 0);
        hBot.addView(text("Bottom screen", 14, TXT, true), new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
        hBot.addView(lblBot);
        c0.addView(hBot);

        sbBot.setMax(100);
        sbBot.setProgress(curBot);
        sbBot.getProgressDrawable().setColorFilter(new android.graphics.BlendModeColorFilter(acc(), android.graphics.BlendMode.SRC_IN));
        sbBot.setOnSeekBarChangeListener(new android.widget.SeekBar.OnSeekBarChangeListener() {
            @Override public void onProgressChanged(android.widget.SeekBar s, int p, boolean u) {
                if (!u) return;
                lblBot.setText(p + "%");
                if (appJoinBri) { sbTop.setProgress(p); lblTop.setText(p + "%"); }
                long now = android.os.SystemClock.uptimeMillis();
                if (now - lastEmit[0] >= 120) {
                    lastEmit[0] = now;
                    io.execute(() -> client.call((appJoinBri ? "SET_BRI both " : "SET_BRI bot ") + p));
                }
            }
            @Override public void onStartTrackingTouch(android.widget.SeekBar s) { }
            @Override public void onStopTrackingTouch(android.widget.SeekBar s) {
                int p = s.getProgress();
                io.execute(() -> client.call((appJoinBri ? "SET_BRI both " : "SET_BRI bot ") + p));
            }
        });
        c0.addView(sbBot);

        LinearLayout blkRow = new LinearLayout(this);
        blkRow.setOrientation(LinearLayout.HORIZONTAL);
        LinearLayout.LayoutParams brp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        brp.topMargin = 10 * dp;
        TextView bBot = button("Blank Bottom", 0xFF1A1A24, TXT, v -> OverlayService.toggleBlankBot(this));
        TextView bTop = button("Blank Top", 0xFF1A1A24, TXT, v -> OverlayService.toggleBlankTop(this));
        TextView bDim = button("Extra Dim", 0xFF1A1A24, TXT, v -> OverlayService.toggleExtraDim(this));
        TextView bSb = button("Standby Clock", 0xFF1A1A24, TXT, v -> OverlayService.showStandby(this));
        LinearLayout.LayoutParams g1 = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
        LinearLayout.LayoutParams g2 = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
        g2.leftMargin = 6 * dp;
        LinearLayout.LayoutParams g3 = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
        g3.leftMargin = 6 * dp;
        LinearLayout.LayoutParams g4 = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
        g4.leftMargin = 6 * dp;
        blkRow.addView(bBot, g1);
        blkRow.addView(bTop, g2);
        blkRow.addView(bDim, g3);
        blkRow.addView(bSb, g4);
        c0.addView(blkRow, brp);

        if (!ayn) {
            addSwitch(c0, "gov_hz", "Auto Refresh Rate", "60/120 Hz per game (restored on exit)");
        }
        contentBox.addView(c0);

        // Card 1b: Dual-Screen & Video Out
        LinearLayout cDual = card("Dual Screen & Video Output");
        TextView dualLoad = text("Loading...", 12, MUTED, false);
        cDual.addView(dualLoad);
        contentBox.addView(cDual);
        final int genD = pageGen;
        io.execute(() -> {
            JSONObject r = client.call("SYS_GET");
            ui.post(() -> {
                if (genD != pageGen) return;
                cDual.removeView(dualLoad);
                JSONObject s = r != null ? r.optJSONObject("sys") : null;
                if (s == null) { cDual.addView(text("Daemon offline", 12, MUTED, false)); return; }
                addSysToggle(cDual, "force_land", "Force Landscape", "Keep apps in landscape orientation", "1".equals(s.optString("force_land", "1")));
                addSysToggle(cDual, "hdmi_close", "Close Screen on Video Out", "Turn off built-in screen during HDMI/DP output", "1".equals(s.optString("hdmi_close", "1")));
                addSysToggle(cDual, "ultra_black", "OLED Ultra Black", "Hardware deep-black display enhancement", "1".equals(s.optString("ultra_black", "0")));
                LinearLayout swpRow = new LinearLayout(this);
                swpRow.setOrientation(LinearLayout.HORIZONTAL);
                LinearLayout.LayoutParams slp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
                slp.topMargin = 8 * dp;
                swpRow.addView(button("Swap Screens", acc(), onAcc(), v -> runCmd("SWAP_SCREENS", null)));
                cDual.addView(swpRow, slp);
            });
        });

        if (ayn) return;

        // Card 2: Saturation + 20 Screen Filters
        LinearLayout cFlt = card("Color & Screen Filters");
        int curSat = lastStatus != null ? lastStatus.optInt("sat", 100) : 100;
        String curFlt = lastStatus != null ? lastStatus.optString("filter", "off") : "off";
        LinearLayout satHdr = new LinearLayout(this);
        satHdr.setOrientation(LinearLayout.HORIZONTAL);
        satHdr.addView(text("Saturation", 14, TXT, true), new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
        TextView lblSat = text(curSat + "%", 13, acc(), true);
        satHdr.addView(lblSat);
        cFlt.addView(satHdr);

        android.widget.SeekBar sbSat = new android.widget.SeekBar(this);
        sbSat.setMax(100);
        sbSat.setProgress(Math.max(0, Math.min(100, Math.round((curSat - 50) * 100f / 110f))));
        sbSat.getProgressDrawable().setColorFilter(new android.graphics.BlendModeColorFilter(acc(), android.graphics.BlendMode.SRC_IN));
        sbSat.setOnSeekBarChangeListener(new android.widget.SeekBar.OnSeekBarChangeListener() {
            @Override public void onProgressChanged(android.widget.SeekBar s, int p, boolean u) {
                if (!u) return;
                int sat = 50 + Math.round(p * 110f / 100f);
                lblSat.setText(sat + "%");
                long now = android.os.SystemClock.uptimeMillis();
                if (now - lastEmit[0] >= 120) {
                    lastEmit[0] = now;
                    io.execute(() -> client.call("SET_SAT " + sat));
                }
            }
            @Override public void onStartTrackingTouch(android.widget.SeekBar s) { }
            @Override public void onStopTrackingTouch(android.widget.SeekBar s) {
                int sat = 50 + Math.round(s.getProgress() * 110f / 100f);
                io.execute(() -> client.call("SET_SAT " + sat));
            }
        });
        cFlt.addView(sbSat);

        String[][] flts = {
            {"off", "Off"}, {"vivid", "Vivid"}, {"crt", "CRT"}, {"aperture", "Aperture"}, {"shadow", "Shadow"},
            {"softcrt", "Soft CRT"}, {"scan", "Scanlines"}, {"vhs", "VHS"}, {"lcd", "LCD grid"}, {"dot", "Dot matrix"},
            {"gb", "Game Boy"}, {"pocket", "GB Pocket"}, {"gblight", "GB Light"}, {"gba", "GBA"}, {"nds", "DS"},
            {"psp", "PSP"}, {"film", "Film"}, {"warm", "Warm"}, {"bw", "B&W"}, {"sepia", "Sepia"}
        };
        final Map<String, TextView> fltBtns = new LinkedHashMap<>();
        for (int r = 0; r < flts.length; r += 5) {
            LinearLayout fRow = new LinearLayout(this);
            fRow.setOrientation(LinearLayout.HORIZONTAL);
            LinearLayout.LayoutParams flp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
            flp.topMargin = 6 * dp;
            for (int k = 0; k < 5 && r + k < flts.length; k++) {
                final String fid = flts[r + k][0];
                boolean on = fid.equals(curFlt);
                TextView fb = button(flts[r + k][1], on ? acc() : 0xFF16161D, on ? onAcc() : TXT, v -> {
                    for (Map.Entry<String, TextView> e : fltBtns.entrySet()) {
                        boolean sel = e.getKey().equals(fid);
                        e.getValue().setBackground(pill(sel ? acc() : 0xFF16161D, sel ? acc() : 0xFF282834, 8 * dp));
                        e.getValue().setTextColor(sel ? onAcc() : TXT);
                    }
                    OverlayService.setFilterOverlay(this, fid);
                    runCmd("SET_FILTER " + fid, null);
                });
                fb.setTextSize(11.5f);
                fb.setPadding(4 * dp, 7 * dp, 4 * dp, 7 * dp);
                LinearLayout.LayoutParams blp = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
                if (k > 0) blp.leftMargin = 6 * dp;
                fRow.addView(fb, blp);
                fltBtns.put(fid, fb);
            }
            cFlt.addView(fRow, flp);
        }
        contentBox.addView(cFlt);
    }

    private void buildLights() {
        boolean ayn = isAynMode();
        builtEngineMode = ayn ? "ayn" : "thor";
        // Dedicated Lights tab (Voimathor-style; AYN System mode only when AYN toggle is ON)
        LinearLayout c1 = card("Stick Lights");
        LinearLayout pvRow = new LinearLayout(this);
        pvRow.setOrientation(LinearLayout.HORIZONTAL);
        pvRow.setGravity(Gravity.CENTER_VERTICAL);
        pvRow.setPadding(0, 4 * dp, 0, 10 * dp);
        LinearLayout pvTxt = new LinearLayout(this);
        pvTxt.setOrientation(LinearLayout.VERTICAL);
        pvTxt.addView(text("Live Preview", 15, TXT, true));
        pvTxt.addView(text("Real-time output matching physical SN3112 LEDs", 12, MUTED, false));
        pvRow.addView(pvTxt, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
        ledPreview = new GaugeView.LedPreviewView(this);
        pvRow.addView(ledPreview, new LinearLayout.LayoutParams(130 * dp, 52 * dp));
        c1.addView(pvRow);

        if (ayn) {
            addSeg(c1, "led_mode", "Mode (Row 1)", "System leaves sticks to Odin; Static/Breath/Rainbow run in Rust",
                    new String[]{"system", "off", "static", "breath", "rainbow"},
                    new String[]{"System", "Off", "Static", "Breath", "Rainbow"});
        } else {
            addSeg(c1, "led_mode", "Mode (Row 1)", "Direct SN3112 Rust LED engine",
                    new String[]{"off", "static", "breath", "rainbow"},
                    new String[]{"Off", "Static", "Breath", "Rainbow"});
        }
        addSeg(c1, "led_mode", "Mode (Row 2)", "Dynamic status, real screen-capture Ambient & FPS modes",
                new String[]{"cycle", "ambient", "temp", "battery", "fps"},
                new String[]{"Cycle", "Ambient", "Temp", "Battery", "FPS"});
        addSeg(c1, "led_game", "In-Game Override", "Same keeps main mode; pick another mode while gaming",
                new String[]{"same", "off", "ambient", "temp", "fps"},
                new String[]{"Same", "Off", "Ambient", "Temp", "FPS"});

        LinearLayout swRow = new LinearLayout(this);
        swRow.setOrientation(LinearLayout.HORIZONTAL);
        swRow.setPadding(0, 8 * dp, 0, 8 * dp);
        swRow.addView(text("Preset Color", 14, TXT, true), new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
        String[][] palette = {
            {"ff8a33", "Orange"}, {"ff2a1a", "Red"}, {"34d399", "Green"},
            {"3f6bff", "Blue"}, {"9b5cff", "Purple"}, {"22c7e6", "Cyan"}, {"ffffff", "White"}
        };
        String initHex = lastStatus != null && lastStatus.optJSONObject("cfg") != null
                ? lastStatus.optJSONObject("cfg").optString("led_c1", "ff8a33") : "ff8a33";
        final ColorPickerView picker = new ColorPickerView(
                this,
                new String[]{"both", "led_c1", "led_c2", "led_c3", "led_c4"},
                new String[]{"Both", "Left Stick", "Right Stick", "Cycle 3", "Cycle 4"},
                initHex,
                (slotKey, hex6, fin) -> {
                    if ("both".equals(slotKey)) {
                        setKey("led_link", "1");
                        setKey("led_c1", hex6);
                        setKey("led_c2", hex6);
                    } else {
                        if ("led_c2".equals(slotKey)) setKey("led_link", "0");
                        setKey(slotKey, hex6);
                    }
                    String m = lastStatus != null && lastStatus.optJSONObject("cfg") != null
                            ? lastStatus.optJSONObject("cfg").optString("led_mode", "static") : "static";
                    if (fin && ("system".equals(m) || "off".equals(m))) {
                        setKey("led_mode", "static");
                    }
                });
        picker.setSlotResolver(slot -> {
            JSONObject cfgNow = lastStatus != null ? lastStatus.optJSONObject("cfg") : null;
            return cfgNow != null ? cfgNow.optString("both".equals(slot) ? "led_c1" : slot, "ff8a33") : "ff8a33";
        });
        for (String[] p : palette) {
            final String hex = p[0];
            View dot = new View(this);
            dot.setBackground(pill(0xFF000000 | Integer.parseInt(hex, 16), 0xFF3A3A46, 14 * dp));
            dot.setFocusable(true);
            dot.setDefaultFocusHighlightEnabled(false);
            dot.setOnClickListener(v -> {
                v.performHapticFeedback(HapticFeedbackConstants.VIRTUAL_KEY);
                picker.setHex(hex);
                String slot = picker.getActiveSlot();
                if ("both".equals(slot)) {
                    setKey("led_link", "1");
                    setKey("led_c1", hex);
                    setKey("led_c2", hex);
                } else {
                    if ("led_c2".equals(slot)) setKey("led_link", "0");
                    setKey(slot, hex);
                }
                String m = lastStatus != null && lastStatus.optJSONObject("cfg") != null
                        ? lastStatus.optJSONObject("cfg").optString("led_mode", "static") : "static";
                if ("system".equals(m) || "off".equals(m)) {
                    setKey("led_mode", "static");
                }
            });
            LinearLayout.LayoutParams dlp = new LinearLayout.LayoutParams(30 * dp, 30 * dp);
            dlp.leftMargin = 8 * dp;
            swRow.addView(dot, dlp);
        }
        c1.addView(swRow);

        TextView cpLbl = text("Custom Color", 13, MUTED, true);
        cpLbl.setPadding(0, 4 * dp, 0, 4 * dp);
        c1.addView(cpLbl);
        c1.addView(picker);

        addSwitch(c1, "led_link", "Same Color Both Sticks", "Off lets right stick run opposite phase in Rainbow");
        addStepper(c1, "led_speed", "Animation Speed (1–10)", "Breath, Rainbow, Cycle speed", 1, 10, 1);
        addStepper(c1, "led_bri", "Brightness (%)", "Synced with Odin QS slider (anti-fight rewrite)", 0, 100, 5);
        addSwitch(c1, "led_lowbatt", "Low Battery Warning", "Red pulse below 15% on battery");
        addSwitch(c1, "led_heat", "Heat Warning", "Orange flash near temperature limit");
        addSwitch(c1, "led_charge", "Charging Glow", "Green breathing while charging");
        contentBox.addView(c1);
    }

    private void buildControls() {
        boolean ayn = isAynMode();
        builtEngineMode = ayn ? "ayn" : "thor";
        if (ayn) {
            contentBox.addView(buildProfileHintCard("AYN Thor Stock profile active · Crosshair, Auto ABXY & Thor Keys RS stay saved under Thor Tuner."));
            LinearLayout c2 = card("AYN Thor Stock Controls");
            addSwitch(c2, "ayn_dash", "AYN Button → Thor Manager", "On: Thor Manager RS · Off: Stock AYN Control Center");
            TextView ctlLoad = text("Loading AYN controls...", 12, MUTED, false);
            c2.addView(ctlLoad);
            contentBox.addView(c2);
            final int genC1 = pageGen;
            io.execute(() -> {
                JSONObject r = client.call("SYS_GET");
                ui.post(() -> {
                    if (genC1 != pageGen) return;
                    c2.removeView(ctlLoad);
                    JSONObject s = r != null ? r.optJSONObject("sys") : null;
                    if (s == null) { c2.addView(text("Daemon offline", 12, MUTED, false)); return; }
                    // Focus Lock: 0 = Auto, 1 = Top screen, 2 = Bottom screen
                    String curFl = s.optString("focus_lock", "0");
                    LinearLayout flWrap = new LinearLayout(this);
                    flWrap.setOrientation(LinearLayout.VERTICAL);
                    flWrap.setPadding(0, 6 * dp, 0, 6 * dp);
                    flWrap.addView(text("Focus Lock", 14, TXT, true));
                    flWrap.addView(text("Lock gamepad focus to Top screen, Bottom screen, or Auto", 12, MUTED, false));
                    LinearLayout flRow = new LinearLayout(this);
                    flRow.setOrientation(LinearLayout.HORIZONTAL);
                    LinearLayout.LayoutParams fllp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
                    fllp.topMargin = 6 * dp;
                    String[][] flOpts = {{"0", "Auto"}, {"1", "Top"}, {"2", "Bottom"}};
                    final Map<String, TextView> flBtns = new LinkedHashMap<>();
                    for (int i = 0; i < flOpts.length; i++) {
                        final String fv = flOpts[i][0];
                        boolean on = fv.equals(curFl);
                        TextView fb = button(flOpts[i][1], on ? acc() : 0xFF16161D, on ? onAcc() : TXT, v -> {
                            for (Map.Entry<String, TextView> e : flBtns.entrySet()) {
                                boolean sel = e.getKey().equals(fv);
                                e.getValue().setBackground(pill(sel ? acc() : 0xFF16161D, sel ? acc() : 0xFF282834, 8 * dp));
                                e.getValue().setTextColor(sel ? onAcc() : TXT);
                            }
                            runCmd("SYS_SET focus_lock " + fv, null);
                        });
                        LinearLayout.LayoutParams blp = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
                        if (i > 0) blp.leftMargin = 6 * dp;
                        flRow.addView(fb, blp);
                        flBtns.put(fv, fb);
                    }
                    flWrap.addView(flRow, fllp);
                    c2.addView(flWrap);

                    addSysToggle(c2, "syskey_focus_lock", "Home & Back Focus Lock", "Keep Home and Back buttons locked to the focused screen", "1".equals(s.optString("syskey_focus_lock", "0")));
                    addSysToggle(c2, "ayn_ime_bot", "AYN Bottom-Screen Keyboard", "Show system keyboard on Display 4 when Thor Keys is off", "1".equals(s.optString("ayn_ime_bot", "1")));
                    addSysToggle(c2, "floating_icon", "AYN Floating Sidebar", "Show or hide AYN Game Assistant floating handle", "1".equals(s.optString("floating_icon", "1")));
                    addSysToggle(c2, "home_guard", "Prevent Accidental Home", "Require double press on Home inside apps", "1".equals(s.optString("home_guard", "0")));
                    addSysToggle(c2, "pad_mouse", "Gamepad to Mouse", "Use left stick as system mouse pointer", "1".equals(s.optString("pad_mouse", "0")));
                    addSysToggle(c2, "key_adapter", "Key Adapter", "Enable AYN built-in key mapping layer", "1".equals(s.optString("key_adapter", "1")));

                    // L2/R2 Trigger Mode: 0 = Analog, 1 = Digital, 2 = Both
                    String curTr = s.optString("trigger_mode", "2");
                    LinearLayout trWrap = new LinearLayout(this);
                    trWrap.setOrientation(LinearLayout.VERTICAL);
                    trWrap.setPadding(0, 6 * dp, 0, 6 * dp);
                    trWrap.addView(text("L2/R2 Trigger Mode", 14, TXT, true));
                    trWrap.addView(text("Switch L2/R2 between analog, digital, or both", 12, MUTED, false));
                    LinearLayout trRow = new LinearLayout(this);
                    trRow.setOrientation(LinearLayout.HORIZONTAL);
                    LinearLayout.LayoutParams trlp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
                    trlp.topMargin = 6 * dp;
                    String[][] trOpts = {{"0", "Analog"}, {"1", "Digital"}, {"2", "Both"}};
                    final Map<String, TextView> trBtns = new LinkedHashMap<>();
                    for (int i = 0; i < trOpts.length; i++) {
                        final String tv = trOpts[i][0];
                        boolean on = tv.equals(curTr);
                        TextView tb = button(trOpts[i][1], on ? acc() : 0xFF16161D, on ? onAcc() : TXT, v -> {
                            for (Map.Entry<String, TextView> e : trBtns.entrySet()) {
                                boolean sel = e.getKey().equals(tv);
                                e.getValue().setBackground(pill(sel ? acc() : 0xFF16161D, sel ? acc() : 0xFF282834, 8 * dp));
                                e.getValue().setTextColor(sel ? onAcc() : TXT);
                            }
                            runCmd("SYS_SET trigger_mode " + tv, null);
                        });
                        LinearLayout.LayoutParams blp = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
                        if (i > 0) blp.leftMargin = 6 * dp;
                        trRow.addView(tb, blp);
                        trBtns.put(tv, tb);
                    }
                    trWrap.addView(trRow, trlp);
                    c2.addView(trWrap);
                });
            });
            return;
        }

        LinearLayout c1 = card("Gamepad & Overlays");
        int po = lastStatus != null ? lastStatus.optInt("pad_ovr", -1) : -1;
        String curPad = po < 0 ? "auto" : (po == 1 ? "nintendo" : po == 2 ? "off" : "xbox");
        c1.addView(text("Button layout", 14, TXT, true));
        LinearLayout pRow = new LinearLayout(this);
        pRow.setOrientation(LinearLayout.HORIZONTAL);
        LinearLayout.LayoutParams plp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        plp.topMargin = 6 * dp;
        String[][] pads = {{"auto", "Auto"}, {"xbox", "Xbox / PS5"}, {"nintendo", "Nintendo"}, {"off", "Off"}};
        final Map<String, TextView> pBtns = new LinkedHashMap<>();
        for (int i = 0; i < pads.length; i++) {
            final String pv = pads[i][0];
            boolean on = pv.equals(curPad);
            TextView b = button(pads[i][1], on ? acc() : 0xFF16161D, on ? onAcc() : TXT, v -> {
                for (Map.Entry<String, TextView> e : pBtns.entrySet()) {
                    boolean sel = e.getKey().equals(pv);
                    e.getValue().setBackground(pill(sel ? acc() : 0xFF16161D, sel ? acc() : 0xFF282834, 8 * dp));
                    e.getValue().setTextColor(sel ? onAcc() : TXT);
                }
                runCmd("SET_PAD " + pv, null);
            });
            LinearLayout.LayoutParams blp = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
            if (i > 0) blp.leftMargin = 6 * dp;
            pRow.addView(b, blp);
            pBtns.put(pv, b);
        }
        c1.addView(pRow, plp);

        TextView xLbl = text("Crosshair", 14, TXT, true);
        xLbl.setPadding(0, 12 * dp, 0, 0);
        c1.addView(xLbl);
        LinearLayout xRow = new LinearLayout(this);
        xRow.setOrientation(LinearLayout.HORIZONTAL);
        String[][] xhs = {{"off", "Off"}, {"dot", "Dot"}, {"cross", "Cross"}, {"circle", "Circle"}};
        final Map<String, TextView> xBtns = new LinkedHashMap<>();
        for (int i = 0; i < xhs.length; i++) {
            final String xv = xhs[i][0];
            boolean on = xv.equals(appCrosshair);
            TextView b = button(xhs[i][1], on ? acc() : 0xFF16161D, on ? onAcc() : TXT, v -> {
                appCrosshair = xv;
                for (Map.Entry<String, TextView> e : xBtns.entrySet()) {
                    boolean sel = e.getKey().equals(xv);
                    e.getValue().setBackground(pill(sel ? acc() : 0xFF16161D, sel ? acc() : 0xFF282834, 8 * dp));
                    e.getValue().setTextColor(sel ? onAcc() : TXT);
                }
                OverlayService.setCrosshairMode(this, xv);
                runCmd("SET_CROSSHAIR " + xv, null);
            });
            LinearLayout.LayoutParams blp = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
            if (i > 0) blp.leftMargin = 6 * dp;
            xRow.addView(b, blp);
            xBtns.put(xv, b);
        }
        c1.addView(xRow, plp);

        addSwitch(c1, "pad_layout", "Auto ABXY Pad Layout", "Nintendo for Switch/3DS/Wii/GC, Xbox for PC/Android");
        addSwitch(c1, "chord_shortcuts", "Controller Chords", "Select+Start saves clip · L3+R3 swaps screens");
        addSwitch(c1, "ayn_dash", "AYN Button → Thor Manager", "Press physical AYN button to toggle Display 4 panel");
        addSwitch(c1, "bottom_keys", "Thor Keys RS (Bottom-Screen IME)", "0 px top keyboard, full OLED keyboard on Display 4");
        LinearLayout hudRow = new LinearLayout(this);
        hudRow.setOrientation(LinearLayout.HORIZONTAL);
        LinearLayout.LayoutParams hlp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        hlp.topMargin = 8 * dp;
        hudRow.addView(button("Toggle Game HUD", acc(), onAcc(), v -> OverlayService.toggleHud(this)));
        c1.addView(hudRow, hlp);
        contentBox.addView(c1);

        LinearLayout c2 = card("Bottom Screen & Controls");
        addSwitch(c2, "bottom_blank", "Bottom Screen Auto-Blank", "Blank bottom screen in single-screen games");
        addStepper(c2, "bottom_delay", "Bottom Blank Delay (s)", "Seconds before blanking bottom screen", 1, 30, 1);
        addSwitch(c2, "home_kill", "Close Game on Home", "Force-stop game when leaving to launcher");
        contentBox.addView(c2);
    }

    private void buildAudio() {
        boolean ayn = isAynMode();
        builtEngineMode = ayn ? "ayn" : "thor";
        if (ayn) {
            contentBox.addView(buildProfileHintCard("AYN Thor Stock profile active · ThorDsp speaker EQ stays saved under Thor Tuner."));
        }
        LinearLayout c0 = card("Media Volume");
        android.media.AudioManager am = (android.media.AudioManager) getSystemService(AUDIO_SERVICE);
        int maxV = am != null ? Math.max(1, am.getStreamMaxVolume(android.media.AudioManager.STREAM_MUSIC)) : 15;
        int curV = am != null ? Math.round(am.getStreamVolume(android.media.AudioManager.STREAM_MUSIC) * 100f / maxV) : 50;
        LinearLayout vh = new LinearLayout(this);
        vh.setOrientation(LinearLayout.HORIZONTAL);
        vh.addView(text("Media Volume", 14, TXT, true), new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
        TextView lblV = text(curV + "%", 13, acc(), true);
        vh.addView(lblV);
        c0.addView(vh);

        android.widget.SeekBar sbV = new android.widget.SeekBar(this);
        sbV.setMax(100);
        sbV.setProgress(curV);
        sbV.getProgressDrawable().setColorFilter(new android.graphics.BlendModeColorFilter(acc(), android.graphics.BlendMode.SRC_IN));
        sbV.setOnSeekBarChangeListener(new android.widget.SeekBar.OnSeekBarChangeListener() {
            @Override public void onProgressChanged(android.widget.SeekBar s, int p, boolean u) {
                if (!u || am == null) return;
                lblV.setText(p + "%");
                am.setStreamVolume(android.media.AudioManager.STREAM_MUSIC, Math.round(p * maxV / 100f), 0);
            }
            @Override public void onStartTrackingTouch(android.widget.SeekBar s) { }
            @Override public void onStopTrackingTouch(android.widget.SeekBar s) { }
        });
        c0.addView(sbV);
        contentBox.addView(c0);

        LinearLayout c1 = card("Speaker DSP (ThorDsp)");
        TextView dspState = text("Loading...", 12, MUTED, false);
        c1.addView(dspState);
        addSwitch(c1, "speaker", "Enable Speaker DSP", "Active on speaker output (auto-off on BT/headphones)");
        LinearLayout presetSlot = new LinearLayout(this);
        presetSlot.setOrientation(LinearLayout.VERTICAL);
        c1.addView(presetSlot);
        if (!ayn) contentBox.addView(c1);

        LinearLayout c2 = card("Mono Audio");
        TextView monoLoad = text("Loading...", 12, MUTED, false);
        c2.addView(monoLoad);
        contentBox.addView(c2);

        final int genA = pageGen;
        io.execute(() -> {
            JSONObject r = client.call("SYS_GET");
            ui.post(() -> {
                if (genA != pageGen) return;
                JSONObject s = r != null ? r.optJSONObject("sys") : null;
                c2.removeView(monoLoad);
                if (s == null) {
                    dspState.setText(I18n.tr("Daemon offline"));
                    return;
                }
                boolean run = s.optBoolean("dsp_running", false);
                dspState.setText(I18n.tr(run ? "ThorDsp active (6-band EQ)" : "Idle / standby"));
                dspState.setTextColor(run ? 0xFF34D399 : MUTED);

                String curP = s.optString("dsp_preset", "std");
                String[][] ps = {{"std", "Standard"}, {"bass", "Bass +4"}, {"voice", "Voice"}, {"night", "Night"}};
                LinearLayout row = new LinearLayout(this);
                row.setOrientation(LinearLayout.HORIZONTAL);
                LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
                rlp.topMargin = 8 * dp;
                final Map<String, TextView> pBtns = new LinkedHashMap<>();
                for (int i = 0; i < ps.length; i++) {
                    final String pv = ps[i][0];
                    boolean on = pv.equals(curP);
                    TextView b = button(ps[i][1], on ? acc() : 0xFF16161D, on ? onAcc() : TXT, v -> {
                        for (Map.Entry<String, TextView> e : pBtns.entrySet()) {
                            boolean sel = e.getKey().equals(pv);
                            e.getValue().setBackground(pill(sel ? acc() : 0xFF16161D, sel ? acc() : 0xFF282834, 8 * dp));
                            e.getValue().setTextColor(sel ? onAcc() : TXT);
                        }
                        runCmd("DSP_PRESET " + pv, null);
                    });
                    LinearLayout.LayoutParams blp = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
                    if (i > 0) blp.leftMargin = 6 * dp;
                    row.addView(b, blp);
                    pBtns.put(pv, b);
                }
                presetSlot.removeAllViews();
                presetSlot.addView(row, rlp);

                LinearLayout mRow = new LinearLayout(this);
                mRow.setOrientation(LinearLayout.HORIZONTAL);
                mRow.setGravity(Gravity.CENTER_VERTICAL);
                LinearLayout mTxt = new LinearLayout(this);
                mTxt.setOrientation(LinearLayout.VERTICAL);
                mTxt.addView(text("Mono Audio", 14, TXT, true));
                mTxt.addView(text("Combine left/right channels", 12, MUTED, false));
                mRow.addView(mTxt, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
                Switch mSw = new Switch(this);
                mSw.setChecked("1".equals(s.optString("mono", "0")));
                mSw.setDefaultFocusHighlightEnabled(false);
                mSw.setOnCheckedChangeListener((b, chk) -> runCmd("SYS_SET mono " + (chk ? "1" : "0"), null));
                mRow.addView(mSw);
                c2.addView(mRow);
            });
        });
    }

    private void buildNet() {
        LinearLayout c1 = card("Network (Direct /proc/sys/net in Rust)");
        addSwitch(c1, "wifi_lowlatency", "Wi-Fi Low Latency", "Disables background Wi-Fi/BLE scan stalls");
        addSwitch(c1, "tcp_tune", "TCP Buffer & FastOpen Tune", "16 MB windows, fastopen=3, mtu_probing=1");
        addSwitch(c1, "fq_codel", "FQ-CoDel Anti-Bufferbloat", "Fair queueing on wlan0 tx queues");
        contentBox.addView(c1);

        LinearLayout c2 = card("Storage I/O (Direct /sys/block/sda)");
        addSwitch(c2, "io_sched", "mq-deadline Scheduler", "Prevents large reads stalling game asset loads");
        addSwitch(c2, "io_tune", "512 KB Read-Ahead & No iostats", "Faster ROM & PC game streaming");
        contentBox.addView(c2);
    }

    private void buildSleep() {
        LinearLayout c0 = card("Battery Health & Diagnostics");
        TextView batLoad = text("Loading battery telemetry...", 12, MUTED, false);
        c0.addView(batLoad);
        contentBox.addView(c0);
        final int genB1 = pageGen;
        io.execute(() -> {
            JSONObject r = client.call("BATTERY");
            ui.post(() -> {
                if (genB1 != pageGen) return;
                c0.removeView(batLoad);
                JSONObject b = r != null ? r.optJSONObject("bat") : null;
                if (b == null) {
                    c0.addView(text("Daemon unreachable", 13, 0xFFFF5A4F, true));
                    return;
                }
                int cyc = b.optInt("cycles", -1);
                String cycStr = cyc >= 0 ? String.valueOf(cyc) : "—";
                double est = b.optDouble("est_h", 0.0);
                String estStr = est > 0.1 ? String.format(java.util.Locale.US, " · ~%.1fh", est) : "";
                c0.addView(text(String.format(java.util.Locale.US,
                        "%d%% (%s) · %.1f°C · %.2fV · %.0f mA (%.1fW)%s",
                        b.optInt("pct", 0), I18n.tr(b.optString("status", "-")),
                        b.optDouble("temp", 0.0), b.optDouble("volt", 0.0),
                        b.optDouble("ma", 0.0), b.optDouble("watts", 0.0), estStr), 13, TXT, true));
                c0.addView(text(String.format(java.util.Locale.US,
                        I18n.isEs()
                                ? "Salud: %s (%.1f%%) · %d / %d mAh · Ciclos: %s"
                                : "Health: %s (%.1f%%) · %d / %d mAh · Cycles: %s",
                        I18n.tr(b.optString("health", "Good")), b.optDouble("health_pct", 100.0),
                        b.optInt("full_mah", 0), b.optInt("design_mah", 0), cycStr), 12, MUTED, false));
            });
        });

        LinearLayout cBatProt = card("Battery Protection");
        TextView bpLoad = text("Loading...", 12, MUTED, false);
        cBatProt.addView(bpLoad);
        contentBox.addView(cBatProt);
        final int genB2 = pageGen;
        io.execute(() -> {
            JSONObject r = client.call("SYS_GET");
            ui.post(() -> {
                if (genB2 != pageGen) return;
                cBatProt.removeView(bpLoad);
                JSONObject s = r != null ? r.optJSONObject("sys") : null;
                if (s == null) { cBatProt.addView(text("Daemon offline", 12, MUTED, false)); return; }
                addSysToggle(cBatProt, "direct_pwr", "Direct Power Supply (Bypass)", "Power Thor directly from USB without charging battery", "1".equals(s.optString("direct_pwr", "0")));
                addSysToggle(cBatProt, "charge_5v", "5V Charge Limit", "Limit USB input to cool 5V charging", "1".equals(s.optString("charge_5v", "0")));
                addSysToggle(cBatProt, "soh_protect", "SoH Battery Protect", "Protect battery voltage when health drops below 80%", "1".equals(s.optString("soh_protect", "1")));
            });
        });

        LinearLayout c1 = card("Wi-Fi-Safe Sleep & Standby");
        addSeg(c1, "charge_cap", "Custom Charge Limit", "Stops charging via bypass, resumes 5% below limit",
                new String[]{"0", "70", "80", "85", "90"},
                new String[]{"Off", "70%", "80%", "85%", "90%"});
        addSeg(c1, "sleep_poweroff", "Auto Power-Off While Asleep", "Shut down sleeping Thor on battery below level",
                new String[]{"0", "3", "5", "10"},
                new String[]{"Off", "3%", "5%", "10%"});
        addSwitch(c1, "lid_guard", "Lid Guard", "Sleep on lid close (stays awake while docked)");
        addSwitch(c1, "lid_charge", "Lid-Closed Charging", "Allow charging while lid is closed even if bypass is on");
        addSwitch(c1, "sleep_saver", "Safe Sleep Saver", "Turns off sensors & battery saver on sleep (keeps Wi-Fi & Doze deadlock-free)");
        addSwitch(c1, "gov_sleep", "Sleep Clocks", "Drop clocks to minimum when screen is off");
        addSwitch(c1, "sleep_freeze", "Freeze Game on Lid Close", "Pause running game while screen is off");
        contentBox.addView(c1);

        LinearLayout c2 = card("Storage Maintenance");
        addSwitch(c2, "clean_trim", "Include TRIM in Cache Clean", "Also run UFS fstrim when running Clean Cache");
        addSeg(c2, "dexopt_mode", "Compile Mode", "speed = max runtime performance (used by Compile Apps)",
                new String[]{"speed", "speed-profile", "everything"},
                new String[]{"Speed", "Profile", "Everything"});
        contentBox.addView(c2);
    }

    private void addSysToggle(LinearLayout parent, String sysKey, String title, String sub, boolean checked) {
        LinearLayout row = new LinearLayout(this);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setPadding(0, 6 * dp, 0, 6 * dp);
        LinearLayout left = new LinearLayout(this);
        left.setOrientation(LinearLayout.VERTICAL);
        left.addView(text(title, 14, TXT, true));
        left.addView(text(sub, 12, MUTED, false));
        row.addView(left, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
        Switch sw = new Switch(this);
        sw.setChecked(checked);
        sw.setDefaultFocusHighlightEnabled(false);
        sw.setOnCheckedChangeListener((b, chk) -> runCmd("SYS_SET " + sysKey + " " + (chk ? "1" : "0"), null));
        row.addView(sw);
        parent.addView(row);
    }

    private void buildHealthHub() {
        LinearLayout tabs = new LinearLayout(this);
        tabs.setOrientation(LinearLayout.HORIZONTAL);
        LinearLayout.LayoutParams tlp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        tlp.bottomMargin = 12 * dp;
        String[][] sub = {{"health", "Health"}, {"history", "History"}, {"logs", "Logs"}};
        for (int i = 0; i < sub.length; i++) {
            final String sid = sub[i][0];
            boolean on = sid.equals(healthSubTab);
            TextView b = button(sub[i][1], on ? acc() : 0xFF16161D, on ? onAcc() : TXT, v -> {
                healthSubTab = sid;
                showPage("system");
            });
            LinearLayout.LayoutParams blp = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
            if (i > 0) blp.leftMargin = 8 * dp;
            tabs.addView(b, blp);
        }
        contentBox.addView(tabs, tlp);
        if ("history".equals(healthSubTab)) buildHistory();
        else if ("logs".equals(healthSubTab)) buildLogs();
        else buildHealth();
    }

    private void buildHealth() {
        LinearLayout c = card(null);
        LinearLayout hdr = new LinearLayout(this);
        hdr.setOrientation(LinearLayout.HORIZONTAL);
        hdr.setGravity(Gravity.CENTER_VERTICAL);
        hdr.setPadding(0, 0, 0, 8 * dp);
        hdr.addView(text("System Health", 15, acc(), true), new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
        TextView btnExp = button("Export Report", 0xFF1A1A24, TXT, v -> runCmd("EXPORT_REPORT", null));
        TextView btnCr = button("Crash Log", 0xFF1A1A24, TXT, v -> openCrashLog());
        LinearLayout.LayoutParams bml = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        bml.rightMargin = 6 * dp;
        hdr.addView(btnExp, bml);
        hdr.addView(btnCr, bml);
        hdr.addView(button("Repair All", acc(), onAcc(), v -> {
            runCmd("REPAIR", "Subsystems repaired");
            final int genHr = pageGen;
            ui.postDelayed(() -> { if (genHr == pageGen) showPage("health"); }, 600);
        }));
        c.addView(hdr);
        TextView loading = text("Checking subsystems...", 13, MUTED, false);
        c.addView(loading);
        contentBox.addView(c);
        final int genHl = pageGen;
        io.execute(() -> {
            JSONObject r = client.call("HEALTH");
            ui.post(() -> {
                if (genHl != pageGen) return;
                c.removeView(loading);
                JSONArray items = r != null ? r.optJSONArray("items") : null;
                if (items == null) {
                    c.addView(text("Daemon unreachable", 14, 0xFFFF5A4F, true));
                    return;
                }
                for (int i = 0; i < items.length(); i++) {
                    JSONObject it = items.optJSONObject(i);
                    if (it == null) continue;
                    boolean ok = it.optBoolean("ok", false);
                    LinearLayout row = new LinearLayout(this);
                    row.setOrientation(LinearLayout.HORIZONTAL);
                    row.setGravity(Gravity.CENTER_VERTICAL);
                    row.setPadding(0, 8 * dp, 0, 8 * dp);

                    TextView dot = text(ok ? "● " : "▲ ", 14, ok ? 0xFF34D399 : 0xFFFF9F0A, true);
                    row.addView(dot);

                    LinearLayout col = new LinearLayout(this);
                    col.setOrientation(LinearLayout.VERTICAL);
                    col.addView(text(it.optString("name"), 14, TXT, true));
                    col.addView(text(it.optString("detail"), 12, MUTED, false));
                    row.addView(col, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
                    c.addView(row);
                }
            });
        });
    }

    private void openSessionChart(String id, String name) {
        if (id == null || id.isEmpty()) return;
        io.execute(() -> {
            JSONObject r = client.call("SESSION_DETAIL " + id);
            final String csv = r != null ? r.optString("csv", "") : "";
            ui.post(() -> {
                LinearLayout box = new LinearLayout(this);
                box.setOrientation(LinearLayout.VERTICAL);
                box.setBackgroundColor(0xFF0E0E12);
                box.setPadding(16 * dp, 14 * dp, 16 * dp, 14 * dp);
                SessionChartView chart = new SessionChartView(this, csv);
                box.addView(chart, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 240 * dp));
                new android.app.AlertDialog.Builder(this)
                        .setTitle(name)
                        .setView(box)
                        .setPositiveButton("OK", null)
                        .show();
            });
        });
    }

    private void openCrashLog() {
        io.execute(() -> {
            JSONObject r = client.call("CRASHES");
            final String log = r != null ? r.optString("log", "") : "";
            ui.post(() -> new android.app.AlertDialog.Builder(this)
                    .setTitle(I18n.tr("Crash Log"))
                    .setMessage(log.isEmpty() ? I18n.tr("No crashes recorded") : log)
                    .setPositiveButton("OK", null)
                    .setNeutralButton(I18n.tr("Clear"), (d, w) -> runCmd("CRASHES_CLEAR", "Crash log cleared"))
                    .show());
        });
    }

    private void buildLogs() {
        LinearLayout c = card("Rust Daemon Log (thortuner-d)");
        TextView pre = text("Loading...", 12, 0xFFD2D2DC, false);
        pre.setTypeface(Typeface.MONOSPACE);
        c.addView(pre);
        contentBox.addView(c);
        final int genLg = pageGen;
        io.execute(() -> {
            JSONObject r = client.call("LOGS");
            ui.post(() -> {
                if (genLg != pageGen) return;
                JSONArray lines = r != null ? r.optJSONArray("lines") : null;
                if (lines == null || lines.length() == 0) {
                    pre.setText(I18n.tr("No log entries yet"));
                    return;
                }
                StringBuilder sb = new StringBuilder();
                for (int i = 0; i < lines.length(); i++) {
                    sb.append(lines.optString(i)).append('\n');
                }
                pre.setText(sb.toString().trim());
            });
        });
    }

    private void applyLive(JSONObject st) {
        String xh = st.optString("crosshair", "");
        if (!xh.isEmpty()) appCrosshair = xh;
        if (!wizardChecked && resumed && "home".equals(curPage)) {
            JSONObject wcfg = st.optJSONObject("cfg");
            if (wcfg != null) {
                wizardChecked = true;
                if ("0".equals(wcfg.optString("wizard_done", "1"))) {
                    showSetupWizard();
                }
            }
        }
        String th = st.optString("theme", "");
        JSONObject thCfg = st.optJSONObject("cfg");
        boolean surfChg = thCfg != null && ThemeAcc.setSurface(this, thCfg.optString("theme_surface", "oled"));
        boolean accChg = !th.isEmpty() && ThemeAcc.set(this, th);
        if (surfChg || accChg) {
            onThemeAccentChanged();
            return;
        }
        int cpuT = st.optInt("cpu_t", 0);
        int gpuT = st.optInt("gpu_t", 0);
        int maxT = st.optInt("max_t", 0);
        int batP = st.optInt("bat_pct", 0);
        int batT = st.optInt("bat_t", 0);
        double batW = st.optDouble("bat_w", 0.0);
        boolean chg = st.optBoolean("bat_chg", false);
        int gpuM = st.optInt("gpu_mhz", 0);
        int gpuMax = Math.max(1, st.optInt("gpu_max", 680));
        int gpuBusy = st.optInt("gpu_busy", 0);
        int ddrM = st.optInt("ddr_mhz", 0);
        int fanP = st.optInt("fan_pct", 0);
        int fanR = st.optInt("fan_rpm", 0);
        long ramU = st.optLong("ram_used", 0);
        long ramA = st.optLong("ram_avail", 0);
        long ramT = st.optLong("ram_total", 0);
        long swp = st.optLong("swap_used", 0);
        double psi = st.optDouble("psi", 0.0);
        boolean ex = st.optBoolean("exclusive", false);
        boolean leg = st.optBoolean("legacy_thorgov", false);
        long bootMs = st.optLong("boot_ms", 0);
        String gameName = st.optString("game", "");
        double fps = st.optDouble("fps", 0.0);
        int tgtFps = st.optInt("target_fps", 0);
        int hz = st.optInt("hz", 120);
        String bound = st.optString("bound", "");
        String bootMode = st.optString("boot_mode", "none");

        VoimaStyle.setTextIfChanged(chipCpu, "CPU " + cpuT + "°C");
        VoimaStyle.setTextColorIfChanged(chipCpu, GaugeView.heatColor(cpuT, 72, 86, 96));
        VoimaStyle.setTextIfChanged(chipGpu, "GPU " + gpuT + "°C");
        VoimaStyle.setTextColorIfChanged(chipGpu, GaugeView.heatColor(gpuT, 72, 86, 96));
        VoimaStyle.setTextIfChanged(chipBat, batP + "% · " + batT + "°C");
        if (fps > 0.5 && !gameName.isEmpty()) {
            VoimaStyle.setTextIfChanged(chipEng, String.format("%.0f fps", fps));
            VoimaStyle.setTextColorIfChanged(chipEng, tgtFps > 0 && fps >= tgtFps * 0.9 ? VoimaStyle.GREEN : VoimaStyle.AMBER);
        } else if (isAynMode()) {
            VoimaStyle.setTextIfChanged(chipEng, "AYN Thor");
            VoimaStyle.setTextColorIfChanged(chipEng, acc());
        } else {
            VoimaStyle.setTextIfChanged(chipEng, ex ? "Rust (" + bootMs + "ms)" : I18n.tr("Standby"));
            VoimaStyle.setTextColorIfChanged(chipEng, ex ? VoimaStyle.GREEN : VoimaStyle.AMBER);
        }

        if (btnTakeOver != null) {
            int wantVis = (ex && !leg) ? View.GONE : View.VISIBLE;
            if (btnTakeOver.getVisibility() != wantVis) btnTakeOver.setVisibility(wantVis);
        }
        if (btnCapReplay != null) {
            boolean repOn = st.optBoolean("replay", false);
            int repState = repOn ? 1 : 0;
            if (repState != lastReplayShown) {
                lastReplayShown = repState;
                btnCapReplay.setText(I18n.tr(repOn ? "Replay: On" : "Replay"));
                btnCapReplay.setBackground(VoimaStyle.card(repOn ? acc() : VoimaStyle.CHIP, 14 * dp));
                btnCapReplay.setTextColor(repOn ? onAcc() : TXT);
            }
        }
        if (btnBootRs != null && btnBootLeg != null && !bootMode.equals(lastBootShown)) {
            lastBootShown = bootMode;
            boolean isRs = "rs".equals(bootMode);
            boolean isLeg = "legacy".equals(bootMode);
            btnBootRs.setBackground(pill(isRs ? acc() : VoimaStyle.CHIP, isRs ? acc() : VoimaStyle.BORDER, 14 * dp));
            btnBootRs.setTextColor(isRs ? onAcc() : TXT);
            btnBootLeg.setBackground(pill(isLeg ? acc() : VoimaStyle.CHIP, isLeg ? acc() : VoimaStyle.BORDER, 14 * dp));
            btnBootLeg.setTextColor(isLeg ? onAcc() : TXT);
        }

        if (tvBanner != null) {
            String banTxt;
            if (ex) {
                banTxt = I18n.t(
                        "Rust engine active (boot " + bootMs + " ms) · owning fan, thermal guard, LEDs & sleep",
                        "Motor Rust activo (arranque " + bootMs + " ms) · gestiona ventilador, temperatura, LEDs y reposo");
            } else if (leg) {
                banTxt = I18n.t(
                        "Legacy ThorGov is running side-by-side · tap Take Over to switch exclusive control to Rust",
                        "ThorGov original está activo en paralelo · pulsa Tomar control para pasar el control a Rust");
            } else {
                banTxt = I18n.t(
                        "Rust daemon connected (boot " + bootMs + " ms)",
                        "Servicio Rust conectado (arranque " + bootMs + " ms)");
            }
            VoimaStyle.setTextIfChanged(tvBanner, banTxt);
        }
        syncAynChip(isAynMode());
        if (gTemp != null) {
            gTemp.setData((maxT - 30f) / 70f, maxT + "°", "CPU " + cpuT + "° / GPU " + gpuT + "°",
                    GaugeView.heatColor(maxT, 72, 86, 96));
            gGpu.setData(gpuM / (float) gpuMax, gpuM + " MHz", I18n.busyLabel(gpuBusy) + " · DDR " + ddrM, acc());
            gFan.setData(fanP / 100f, fanP + "%", fanR + " rpm", VoimaStyle.CYAN);
            gBat.setData(batP / 100f, batP + "%", (chg ? "+" : "-") + String.format("%.1f W", batW),
                    chg ? VoimaStyle.GREEN : VoimaStyle.BLUE);
        }
        if (spTemp != null) spTemp.push(maxT);
        if (spGpu != null) spGpu.push(gpuM);
        if (tvGame != null) {
            JSONArray cu = st.optJSONArray("cpu_util");
            boolean hasU = cu != null;
            String line = ThorCore.LOADED
                    ? ThorCore.fmtGameLine(gameName, (float) fps, tgtFps, hz, bound,
                    hasU ? cu.optInt(0) : 0, hasU ? cu.optInt(1) : 0, hasU ? cu.optInt(2) : 0,
                    hasU, I18n.isEs())
                    : gameName;
            VoimaStyle.setTextIfChanged(tvGame, line);
            VoimaStyle.setTextColorIfChanged(tvGame, !gameName.isEmpty() ? VoimaStyle.GREEN : acc());
        }
        if (tvClocks != null) {
            JSONArray cm = st.optJSONArray("cpu_mhz");
            JSONArray cc = st.optJSONArray("cpu_cap");
            String c0 = cm != null ? cm.optInt(0) + "/" + (cc != null ? cc.optInt(0) : 0) : "-";
            String c3 = cm != null ? cm.optInt(1) + "/" + (cc != null ? cc.optInt(1) : 0) : "-";
            String c7 = cm != null ? cm.optInt(2) + "/" + (cc != null ? cc.optInt(2) : 0) : "-";
            VoimaStyle.setTextIfChanged(tvClocks, "CPU Little " + c0 + " · Mid " + c3 + " · Big " + c7 + " MHz  |  GPU " + gpuM + "/" + gpuMax + " MHz");
            if (ThorCore.LOADED) {
                VoimaStyle.setTextIfChanged(tvMem, ThorCore.fmtMemLine(ramU, ramT, ramA, swp, (float) psi, I18n.isEs()));
                VoimaStyle.setTextIfChanged(tvNet, ThorCore.fmtNetLine(st.optString("qdisc", "-"), st.optString("io", "-"),
                        (float) st.optDouble("free_gb", 0.0), I18n.isEs()));
            }
        }
        if (ledPreview != null) {
            ledPreview.setLedString(st.optString("led", "off"));
        }
        if (fanCurve != null) {
            JSONObject fcfg = st.optJSONObject("cfg");
            String fprof = fcfg != null ? fcfg.optString("fan_profile", "cool") : "cool";
            int fLim = 85;
            if (fcfg != null) {
                try { fLim = Integer.parseInt(fcfg.optString("temp_limit", "85").trim()); } catch (Exception ignored) { }
            }
            fanCurve.setState(fprof, maxT, fanP, fLim, acc());
        }

        if (!perfModeBtns.isEmpty()) {
            String curPm = st.optString("perf_mode", "");
            if (!curPm.equals(lastPerfShown)) {
                lastPerfShown = curPm;
                for (Map.Entry<String, TextView> e : perfModeBtns.entrySet()) {
                    boolean sel = e.getKey().equals(curPm);
                    e.getValue().setBackground(pill(sel ? acc() : 0xFF16161D, sel ? acc() : 0xFF282834, 8 * dp));
                    e.getValue().setTextColor(sel ? onAcc() : TXT);
                }
            }
        }
        if (btnHz60 != null && btnHz120 != null) {
            int hzBucket = hz <= 60 ? 60 : 120;
            if (hzBucket != lastHzShown) {
                lastHzShown = hzBucket;
                boolean is60 = hzBucket == 60;
                btnHz60.setBackground(pill(is60 ? acc() : 0xFF16161D, is60 ? acc() : 0xFF282834, 8 * dp));
                btnHz60.setTextColor(is60 ? onAcc() : TXT);
                btnHz120.setBackground(pill(!is60 ? acc() : 0xFF16161D, !is60 ? acc() : 0xFF282834, 8 * dp));
                btnHz120.setTextColor(!is60 ? onAcc() : TXT);
            }
        }

        if (btnAynFocus != null && btnAynVib != null && btnAynDp != null) {
            int flMode = st.optInt("focus_lock_mode", st.optBoolean("focus_lock", false) ? 1 : 0);
            boolean vibOn = st.optBoolean("vib_on", true);
            boolean dpOn = st.optBoolean("direct_power", false);
            int mask = (flMode & 3) | (vibOn ? 4 : 0) | (dpOn ? 8 : 0);
            if (mask != lastAynMask) {
                lastAynMask = mask;
                boolean fOn = flMode != 0;
                String flLbl = flMode == 1 ? "Focus: Top" : (flMode == 2 ? "Focus: Bottom" : "Focus: Auto");
                btnAynFocus.setText(I18n.tr(flLbl));
                btnAynFocus.setBackground(pill(fOn ? acc() : 0xFF16161D, fOn ? acc() : 0xFF2E2E3B, 10 * dp));
                btnAynFocus.setTextColor(fOn ? onAcc() : TXT);
                btnAynVib.setBackground(pill(vibOn ? acc() : 0xFF16161D, vibOn ? acc() : 0xFF2E2E3B, 10 * dp));
                btnAynVib.setTextColor(vibOn ? onAcc() : TXT);
                btnAynDp.setBackground(pill(dpOn ? acc() : 0xFF16161D, dpOn ? acc() : 0xFF2E2E3B, 10 * dp));
                btnAynDp.setTextColor(dpOn ? onAcc() : TXT);
            }
        }

        JSONObject cfg = st.optJSONObject("cfg");
        if (cfg != null) {
            String curEngine = cfg.optString("engine_mode", "thor");
            if (!curEngine.equals(builtEngineMode) && ("home".equals(curPage) || "power".equals(curPage) || "display".equals(curPage) || "system".equals(curPage) || "lights".equals(curPage))) {
                builtEngineMode = curEngine;
                showPage(curPage);
                return;
            }
            for (Map.Entry<String, Switch> e : switches.entrySet()) {
                boolean want = "1".equals(cfg.optString(e.getKey(), "0"));
                Switch sw = e.getValue();
                if (sw.isChecked() != want) {
                    sw.setTag("sync");
                    sw.setChecked(want);
                    sw.setTag(null);
                }
            }
            for (Map.Entry<String, TextView> e : stepLabels.entrySet()) {
                String nv = cfg.optString(e.getKey(), "-");
                if (!nv.contentEquals(e.getValue().getText())) {
                    e.getValue().setText(nv);
                }
            }
            for (Map.Entry<String, Map<String, TextView>> g : segGroups.entrySet()) {
                String curVal = cfg.optString(g.getKey(), "");
                if (curVal.equals(segSelected.get(g.getKey()))) continue;
                segSelected.put(g.getKey(), curVal);
                for (Map.Entry<String, TextView> b : g.getValue().entrySet()) {
                    boolean on = b.getKey().equals(curVal);
                    b.getValue().setBackground(pill(on ? acc() : 0xFF16161D, on ? acc() : 0xFF282834, 8 * dp));
                    b.getValue().setTextColor(on ? onAcc() : TXT);
                }
            }
        }
        if (remote != null) remote.update(st);
    }

    private void setKey(String key, String val) {
        io.execute(() -> {
            JSONObject r = client.call("SET " + key + " " + val);
            if (r == null || !r.optBoolean("ok")) {
                final String err = r != null ? r.optString("err", "failed") : "daemon offline";
                ui.post(() -> toast(key + ": " + err));
            } else {
                JSONObject st = client.call("STATUS");
                if (st != null && st.optBoolean("ok")) {
                    mergeCfgDelta(st);
                    lastStatus = st;
                    ui.post(() -> applyLive(st));
                }
            }
        });
    }

    private void runCmd(String cmd, String fallbackMsg) {
        runCmdAnd(cmd, fallbackMsg, null);
    }

    private void runCmdAnd(String cmd, String fallbackMsg, Runnable after) {
        io.execute(() -> {
            JSONObject r = client.call(cmd);
            final boolean ok = r != null && r.optBoolean("ok");
            String msg = ok
                    ? r.optString("msg", fallbackMsg != null ? fallbackMsg : "Done")
                    : "Error: " + (r != null ? r.optString("err") : "daemon offline");
            JSONObject st = client.call("STATUS");
            if (st != null && st.optBoolean("ok")) {
                mergeCfgDelta(st);
                lastStatus = st;
                ui.post(() -> {
                    toast(msg);
                    if (lastStatus != null) applyLive(lastStatus);
                    if (ok && after != null) after.run();
                });
            } else {
                ui.post(() -> {
                    toast(msg);
                    if (ok && after != null) after.run();
                });
            }
        });
    }

    // ---- UI builders ----

    private LinearLayout card(String title) {
        LinearLayout c = new LinearLayout(this);
        c.setOrientation(LinearLayout.VERTICAL);
        c.setBackground(VoimaStyle.card(VoimaStyle.CARD, 22 * dp));
        c.setPadding(18 * dp, 16 * dp, 18 * dp, 16 * dp);
        c.setDefaultFocusHighlightEnabled(false);
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        lp.bottomMargin = 14 * dp;
        c.setLayoutParams(lp);
        if (title != null) {
            TextView h = text(title, 14.5f, TXT, true);
            h.setPadding(0, 0, 0, 10 * dp);
            c.addView(h);
        }
        return c;
    }

    private LinearLayout labeledBox(String lbl, View v, int hPx) {
        LinearLayout box = new LinearLayout(this);
        box.setOrientation(LinearLayout.VERTICAL);
        box.addView(text(lbl, 11, MUTED, false));
        box.addView(v, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, hPx));
        return box;
    }

    private void addSwitch(LinearLayout parent, String key, String title, String sub) {
        LinearLayout row = new LinearLayout(this);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setPadding(0, 8 * dp, 0, 8 * dp);

        LinearLayout txt = new LinearLayout(this);
        txt.setOrientation(LinearLayout.VERTICAL);
        txt.addView(text(title, 14, TXT, true));
        txt.addView(text(sub, 12, MUTED, false));
        row.addView(txt, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));

        Switch sw = new Switch(this);
        sw.setDefaultFocusHighlightEnabled(false);
        sw.setOnCheckedChangeListener((b, chk) -> {
            if ("sync".equals(b.getTag())) return;
            b.performHapticFeedback(HapticFeedbackConstants.VIRTUAL_KEY);
            setKey(key, chk ? "1" : "0");
        });
        row.addView(sw);
        parent.addView(row);
        switches.put(key, sw);
    }

    private void addStepper(LinearLayout parent, String key, String title, String sub, int lo, int hi, int step) {
        LinearLayout row = new LinearLayout(this);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setPadding(0, 8 * dp, 0, 8 * dp);

        LinearLayout txt = new LinearLayout(this);
        txt.setOrientation(LinearLayout.VERTICAL);
        txt.addView(text(title, 14, TXT, true));
        txt.addView(text(sub, 12, MUTED, false));
        row.addView(txt, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));

        TextView valTv = text("-", 14, TXT, true);
        valTv.setMinWidth(42 * dp);
        valTv.setGravity(Gravity.CENTER);

        TextView minus = button("−", 0xFF1A1A24, TXT, v -> stepKey(key, valTv, lo, hi, -step));
        TextView plus  = button("+", 0xFF1A1A24, TXT, v -> stepKey(key, valTv, lo, hi, step));
        row.addView(minus);
        row.addView(valTv);
        row.addView(plus);
        parent.addView(row);
        stepLabels.put(key, valTv);
    }

    private void stepKey(String key, TextView tv, int lo, int hi, int delta) {
        int cur = lo;
        try { cur = Integer.parseInt(tv.getText().toString().trim()); } catch (Exception ignored) { }
        int next = Math.max(lo, Math.min(hi, cur + delta));
        tv.setText(String.valueOf(next));
        setKey(key, String.valueOf(next));
    }

    private void addSeg(LinearLayout parent, String key, String title, String sub, String[] vals, String[] labels) {
        LinearLayout box = new LinearLayout(this);
        box.setOrientation(LinearLayout.VERTICAL);
        box.setPadding(0, 8 * dp, 0, 8 * dp);
        box.addView(text(title, 14, TXT, true));
        box.addView(text(sub, 12, MUTED, false));

        LinearLayout seg = new LinearLayout(this);
        seg.setOrientation(LinearLayout.HORIZONTAL);
        LinearLayout.LayoutParams slp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        slp.topMargin = 6 * dp;

        Map<String, TextView> map = segGroups.computeIfAbsent(key, k -> new LinkedHashMap<>());
        for (int i = 0; i < vals.length; i++) {
            final String val = vals[i];
            TextView b = button(labels[i], 0xFF16161D, TXT, v -> {
                v.performHapticFeedback(HapticFeedbackConstants.VIRTUAL_KEY);
                segSelected.put(key, val);
                for (Map.Entry<String, TextView> e : map.entrySet()) {
                    boolean on = e.getKey().equals(val);
                    e.getValue().setBackground(pill(on ? acc() : 0xFF16161D, on ? acc() : 0xFF282834, 8 * dp));
                    e.getValue().setTextColor(on ? onAcc() : TXT);
                }
                setKey(key, val);
            });
            LinearLayout.LayoutParams blp = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
            if (i > 0) blp.leftMargin = 6 * dp;
            seg.addView(b, blp);
            map.put(val, b);
        }
        box.addView(seg, slp);
        parent.addView(box);
    }

    private TextView text(String s, float sp, int col, boolean bold) {
        TextView tv = new TextView(this);
        tv.setText(I18n.tr(s));
        tv.setTextSize(sp);
        tv.setTextColor(col);
        if (bold) tv.getPaint().setFakeBoldText(true);
        tv.setDefaultFocusHighlightEnabled(false);
        return tv;
    }

    private TextView chip(String s) {
        TextView tv = text(s, 11.5f, TXT, true);
        tv.setPadding(10 * dp, 5 * dp, 10 * dp, 5 * dp);
        tv.setBackground(VoimaStyle.card(VoimaStyle.CHIP, 999 * dp));
        return tv;
    }

    private TextView button(String s, int fill, int col, View.OnClickListener click) {
        TextView tv = text(s, 13, col, true);
        tv.setGravity(Gravity.CENTER);
        tv.setPadding(13 * dp, 9 * dp, 13 * dp, 9 * dp);
        tv.setBackground(VoimaStyle.card(fill == 0xFF16161D || fill == 0xFF1A1A24 ? VoimaStyle.CHIP : fill, 14 * dp));
        tv.setFocusable(true);
        tv.setDefaultFocusHighlightEnabled(false);
        tv.setOnFocusChangeListener((v, hasFocus) -> {
            if (v.getBackground() instanceof GradientDrawable) {
                ((GradientDrawable) v.getBackground()).setStroke(hasFocus ? 3 : 0, hasFocus ? acc() : 0);
            }
        });
        tv.setOnClickListener(click);
        return tv;
    }

    private GradientDrawable pill(int fill, int unusedStroke, int rad) {
        int normFill = (fill == VoimaStyle.CARD2 || fill == 0xFF1A1A24 || fill == 0xFF15151C) ? VoimaStyle.CHIP : fill;
        return VoimaStyle.card(normFill, rad < 14 * dp ? Math.max(rad, 12 * dp) : rad);
    }

    private void toast(String s) {
        Toast.makeText(this, I18n.tr(s), Toast.LENGTH_SHORT).show();
    }

    @Override
    public void onConfigurationChanged(android.content.res.Configuration newConfig) {
        super.onConfigurationChanged(newConfig);
        if (ThemeAcc.refresh(this)) {
            onThemeAccentChanged();
        }
        // Only rebuild views when system language actually changed.
        // Never tear down Display 4 RemotePresentation on theme/uiMode/overlay broadcasts.
        String nextLang = java.util.Locale.getDefault().getLanguage();
        if (nextLang != null && !nextLang.equals(curLang)) {
            curLang = nextLang;
            if (curPage != null) showPage(curPage);
            if (remote != null) {
                hideRemote();
                showRemote();
            }
        }
    }

    private void openSearchDialog() {
        LinearLayout box = new LinearLayout(this);
        box.setOrientation(LinearLayout.VERTICAL);
        box.setPadding(16 * dp, 12 * dp, 16 * dp, 12 * dp);
        box.setBackgroundColor(0xFF0E0E12);

        android.widget.EditText et = new android.widget.EditText(this);
        et.setHint(I18n.tr("Search settings..."));
        et.setTextColor(TXT);
        et.setHintTextColor(MUTED);
        et.setSingleLine(true);
        box.addView(et);

        LinearLayout results = new LinearLayout(this);
        results.setOrientation(LinearLayout.VERTICAL);
        ScrollView sv = new ScrollView(this);
        sv.addView(results);
        box.addView(sv, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 240 * dp));

        android.app.AlertDialog dlg = new android.app.AlertDialog.Builder(this, android.R.style.Theme_DeviceDefault_Dialog)
                .setTitle(I18n.tr("Search"))
                .setView(box)
                .setNegativeButton(I18n.tr("Close"), null)
                .create();

        Runnable render = () -> {
            results.removeAllViews();
            if (!ThorCore.LOADED) return;
            String raw = ThorCore.searchPages(et.getText().toString(), I18n.isEs());
            if (raw == null || raw.isEmpty()) return;
            for (String line : raw.split("\n")) {
                int tab = line.indexOf('\t');
                if (tab <= 0) continue;
                final String target = line.substring(0, tab);
                String label = line.substring(tab + 1);
                TextView row = text(label, 13, TXT, false);
                row.setPadding(10 * dp, 10 * dp, 10 * dp, 10 * dp);
                row.setBackground(pill(0xFF15151C, BORDER, 8 * dp));
                row.setOnClickListener(v -> {
                    dlg.dismiss();
                    showPage(target);
                });
                LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
                lp.topMargin = 6 * dp;
                results.addView(row, lp);
            }
        };
        et.addTextChangedListener(new android.text.TextWatcher() {
            @Override public void beforeTextChanged(CharSequence s, int a, int b, int c) { }
            @Override public void onTextChanged(CharSequence s, int a, int b, int c) { render.run(); }
            @Override public void afterTextChanged(android.text.Editable s) { }
        });
        render.run();
        dlg.show();
    }

    // #23 Optional 3-step first-run onboarding wizard (also re-openable from System & Themes).
    void showSetupWizard() {
        final int[] step = {0};
        final String[] selMode = {isAynMode() ? "ayn" : "thor"};
        final boolean[] selAyn = {true};
        final boolean[] selKeys = {true};
        final String[] selFan = {"cool"};
        final String[] selLed = {"ambient"};

        LinearLayout box = new LinearLayout(this);
        box.setOrientation(LinearLayout.VERTICAL);
        box.setPadding(16 * dp, 12 * dp, 16 * dp, 12 * dp);
        box.setBackgroundColor(0xFF0E0E12);

        TextView titleTv = text("", 15, TXT, true);
        TextView bodyTv = text("", 12.5f, MUTED, false);
        bodyTv.setPadding(0, 4 * dp, 0, 10 * dp);
        LinearLayout opts = new LinearLayout(this);
        opts.setOrientation(LinearLayout.VERTICAL);
        box.addView(titleTv);
        box.addView(bodyTv);
        box.addView(opts);

        android.app.AlertDialog dlg = new android.app.AlertDialog.Builder(this, android.R.style.Theme_DeviceDefault_Dialog)
                .setView(box)
                .setNegativeButton(I18n.tr("Skip"), (d, w) -> setKey("wizard_done", "1"))
                .setPositiveButton(I18n.tr("Next"), null)
                .create();

        Runnable[] render = new Runnable[1];
        render[0] = () -> {
            opts.removeAllViews();
            if (step[0] == 0) {
                titleTv.setText(I18n.tr("Step 1/3 · Active Profile"));
                bodyTv.setText(I18n.tr("Off by default. Enables stock AYN profiles and quick controls."));
                Switch aynOpt = new Switch(this);
                aynOpt.setText(I18n.tr("Enable AYN Thor options (optional)"));
                aynOpt.setTextColor(TXT);
                aynOpt.setChecked("ayn".equals(selMode[0]));
                aynOpt.setOnCheckedChangeListener((b, chk) -> selMode[0] = chk ? "ayn" : "thor");
                opts.addView(aynOpt);
            } else if (step[0] == 1) {
                titleTv.setText(I18n.tr("Step 2/3 · Bottom Screen"));
                bodyTv.setText(I18n.tr("Configure the physical AYN button and bottom keyboard/touchpad."));
                Switch s1 = new Switch(this);
                s1.setText(I18n.tr("AYN Button → Thor Manager"));
                s1.setTextColor(TXT);
                s1.setChecked(selAyn[0]);
                s1.setOnCheckedChangeListener((b, chk) -> selAyn[0] = chk);
                Switch s2 = new Switch(this);
                s2.setText(I18n.tr("Thor Keys RS (Bottom-Screen IME)"));
                s2.setTextColor(TXT);
                s2.setChecked(selKeys[0]);
                s2.setOnCheckedChangeListener((b, chk) -> selKeys[0] = chk);
                opts.addView(s1);
                opts.addView(s2);
            } else {
                titleTv.setText(I18n.tr("Step 3/3 · Fan & LED Preset"));
                bodyTv.setText(I18n.tr("Pick your preferred cooling curve and stick LED mode."));
                LinearLayout fr = new LinearLayout(this);
                fr.setOrientation(LinearLayout.HORIZONTAL);
                String[][] fanOpts = {{"quiet", "Quiet"}, {"balanced", "Balanced"}, {"cool", "Cool"}};
                for (String[] f : fanOpts) {
                    boolean on = f[0].equals(selFan[0]);
                    TextView b = text(f[1], 12, on ? onAcc() : TXT, true);
                    b.setGravity(Gravity.CENTER);
                    b.setPadding(8 * dp, 8 * dp, 8 * dp, 8 * dp);
                    b.setBackground(pill(on ? acc() : 0xFF16161D, on ? acc() : BORDER, 8 * dp));
                    b.setOnClickListener(v -> { selFan[0] = f[0]; render[0].run(); });
                    LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
                    lp.rightMargin = 6 * dp;
                    fr.addView(b, lp);
                }
                opts.addView(fr);
                LinearLayout lr = new LinearLayout(this);
                lr.setOrientation(LinearLayout.HORIZONTAL);
                String[][] ledOpts = "ayn".equals(selMode[0])
                        ? new String[][]{{"ambient", "Ambient"}, {"system", "System"}, {"off", "Off"}}
                        : new String[][]{{"ambient", "Ambient"}, {"static", "Static"}, {"off", "Off"}};
                for (String[] l : ledOpts) {
                    boolean on = l[0].equals(selLed[0]);
                    TextView b = text(l[1], 12, on ? onAcc() : TXT, true);
                    b.setGravity(Gravity.CENTER);
                    b.setPadding(8 * dp, 8 * dp, 8 * dp, 8 * dp);
                    b.setBackground(pill(on ? acc() : 0xFF16161D, on ? acc() : BORDER, 8 * dp));
                    b.setOnClickListener(v -> { selLed[0] = l[0]; render[0].run(); });
                    LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
                    lp.rightMargin = 6 * dp;
                    lp.topMargin = 10 * dp;
                    lr.addView(b, lp);
                }
                opts.addView(lr);
            }
            android.widget.Button pb = dlg.getButton(android.app.AlertDialog.BUTTON_POSITIVE);
            if (pb != null) pb.setText(I18n.tr(step[0] < 2 ? "Next" : "Finish"));
        };
        dlg.setOnShowListener(di -> {
            render[0].run();
            dlg.getButton(android.app.AlertDialog.BUTTON_POSITIVE).setOnClickListener(v -> {
                if (step[0] < 2) {
                    step[0]++;
                    render[0].run();
                } else {
                    setKey("engine_mode", selMode[0]);
                    setKey("ayn_dash", selAyn[0] ? "1" : "0");
                    setKey("bottom_keys", selKeys[0] ? "1" : "0");
                    setKey("fan_profile", selFan[0]);
                    setKey("led_mode", selLed[0]);
                    setKey("wizard_done", "1");
                    dlg.dismiss();
                    ui.postDelayed(() -> showPage("home"), 350);
                }
            });
        });
        dlg.show();
    }

    @Override public void onNavigate(String page) { ui.post(() -> showPage(page)); }
    @Override public void onQuickAction(String cmd) {
        if ("TOGGLE_HUD".equals(cmd)) {
            ui.post(() -> OverlayService.toggleHud(this));
            return;
        }
        if ("SHOW_STANDBY".equals(cmd)) {
            ui.post(() -> OverlayService.showStandby(this));
            return;
        }
        runCmd(cmd, null);
    }
    @Override public void onBack() { ui.post(this::onBackPressed); }

    @Override
    public void onBackPressed() {
        if (!"home".equals(curPage)) {
            showPage("home");
            return;
        }
        super.onBackPressed();
    }
}
