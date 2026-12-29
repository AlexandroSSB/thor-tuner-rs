package dev.thortuner.rs;

import android.app.Presentation;
import android.content.Context;
import android.os.Bundle;
import android.view.Display;
import android.view.Gravity;
import android.widget.GridLayout;
import android.widget.LinearLayout;
import android.widget.TextView;
import org.json.JSONObject;

// Native 120 FPS Voimathor-style Display 4 bottom-screen remote (7 clean icon tabs + tiny optional AYN toggle).
public final class RemotePresentation extends Presentation {
    public interface Host {
        void onNavigate(String page);
        void onQuickAction(String cmd);
        void onBack();
    }

    private final Host host;
    private LinearLayout rootView, gaugeRow, actionsRow;
    private final TextView[] qaBtns = new TextView[4];
    private GaugeView gTemp, gGpu, gBat, gFan;
    private TextView statusTxt, aynBtn;
    private boolean lastAyn = false;
    private final LinearLayout[] tileViews = new LinearLayout[7];
    private final VoimaStyle.NavIcon[] tileIcons = new VoimaStyle.NavIcon[7];
    private final TextView[] tileLabels = new TextView[7];
    private static final String[][] PAGES = {
        {"home", "Home"},
        {"display", "Display"},
        {"power", "Power"},
        {"capture", "Capture"},
        {"sleep", "Sleep"},
        {"lights", "Lights"},
        {"system", "System"}
    };
    private String active = "home";

    public RemotePresentation(Context ctx, Display disp, Host host) {
        super(ctx, disp);
        this.host = host;
    }

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        int dp = Math.round(getContext().getResources().getDisplayMetrics().density);
        LinearLayout root = new LinearLayout(getContext());
        rootView = root;
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackgroundColor(VoimaStyle.BG);
        root.setPadding(16 * dp, 14 * dp, 16 * dp, 14 * dp);
        root.setDefaultFocusHighlightEnabled(false);

        // Minimal Voimathor header with tiny optional AYN toggle chip
        LinearLayout hdr = new LinearLayout(getContext());
        hdr.setOrientation(LinearLayout.HORIZONTAL);
        hdr.setGravity(Gravity.CENTER_VERTICAL);
        TextView brand = new TextView(getContext());
        brand.setText("Thor Tuner RS");
        brand.setTextColor(VoimaStyle.TXT);
        brand.setTextSize(17.5f);
        brand.getPaint().setFakeBoldText(true);
        hdr.addView(brand, new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f));

        statusTxt = new TextView(getContext());
        statusTxt.setText(I18n.tr("Connecting..."));
        statusTxt.setTextColor(VoimaStyle.GREEN);
        statusTxt.setTextSize(12f);
        LinearLayout.LayoutParams slp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT);
        slp.rightMargin = 10 * dp;
        hdr.addView(statusTxt, slp);

        aynBtn = new TextView(getContext());
        aynBtn.setText("● AYN");
        aynBtn.setTextSize(11f);
        aynBtn.getPaint().setFakeBoldText(true);
        aynBtn.setPadding(10 * dp, 5 * dp, 10 * dp, 5 * dp);
        aynBtn.setBackground(VoimaStyle.card(VoimaStyle.CHIP, 999 * dp));
        aynBtn.setTextColor(VoimaStyle.MUTED);
        aynBtn.setOnClickListener(v -> {
            v.performHapticFeedback(android.view.HapticFeedbackConstants.KEYBOARD_TAP);
            boolean nextAyn = !lastAyn;
            lastAyn = nextAyn;
            styleAynBtn();
            host.onQuickAction("SET_ENGINE_PRESET " + (nextAyn ? "ayn" : "thor"));
        });
        hdr.addView(aynBtn);
        root.addView(hdr);

        // Soft borderless 4-gauge card
        LinearLayout gRow = new LinearLayout(getContext());
        gaugeRow = gRow;
        gRow.setOrientation(LinearLayout.HORIZONTAL);
        gRow.setBackground(VoimaStyle.card(VoimaStyle.CARD, 22 * dp));
        gRow.setPadding(8 * dp, 10 * dp, 8 * dp, 6 * dp);
        gTemp = new GaugeView(getContext(), I18n.tr("Temp"));
        gGpu  = new GaugeView(getContext(), "GPU");
        gBat  = new GaugeView(getContext(), I18n.tr("Battery"));
        gFan  = new GaugeView(getContext(), I18n.tr("Fan"));
        for (GaugeView g : new GaugeView[]{gTemp, gGpu, gBat, gFan}) {
            gRow.addView(g, new LinearLayout.LayoutParams(0, 112 * dp, 1f));
        }
        LinearLayout.LayoutParams glp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT);
        glp.topMargin = 12 * dp;
        root.addView(gRow, glp);

        // 7 clean Voimathor icon tiles (4 + 3 balanced rows inside soft borderless rounded cards)
        GridLayout grid = new GridLayout(getContext());
        grid.setColumnCount(4);
        LinearLayout.LayoutParams gridLp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, 0, 1f);
        gridLp.topMargin = 12 * dp;

        for (int i = 0; i < PAGES.length; i++) {
            final String id = PAGES[i][0];
            LinearLayout tile = new LinearLayout(getContext());
            tile.setOrientation(LinearLayout.VERTICAL);
            tile.setGravity(Gravity.CENTER);
            tile.setPadding(6 * dp, 10 * dp, 6 * dp, 10 * dp);
            tile.setDefaultFocusHighlightEnabled(false);

            VoimaStyle.NavIcon ic = new VoimaStyle.NavIcon(getContext(), id);
            LinearLayout.LayoutParams ilp = new LinearLayout.LayoutParams(24 * dp, 24 * dp);
            ilp.bottomMargin = 6 * dp;
            tile.addView(ic, ilp);

            TextView lbl = new TextView(getContext());
            lbl.setText(I18n.tr(PAGES[i][1]));
            lbl.setTextSize(12f);
            lbl.setGravity(Gravity.CENTER);
            lbl.getPaint().setFakeBoldText(true);
            tile.addView(lbl);

            tile.setOnClickListener(v -> {
                setSelectedPage(id);
                host.onNavigate(id);
            });
            VoimaStyle.attachPressScale(tile);
            GridLayout.LayoutParams lp = new GridLayout.LayoutParams();
            lp.width = 0;
            lp.height = 82 * dp;
            lp.columnSpec = GridLayout.spec(i % 4, 1f);
            lp.rowSpec = GridLayout.spec(i / 4);
            lp.setMargins(5 * dp, 6 * dp, 5 * dp, 6 * dp);
            grid.addView(tile, lp);
            tileViews[i] = tile;
            tileIcons[i] = ic;
            tileLabels[i] = lbl;
        }
        root.addView(grid, gridLp);

        // Floating rounded quick dock card
        LinearLayout actions = new LinearLayout(getContext());
        actionsRow = actions;
        actions.setOrientation(LinearLayout.HORIZONTAL);
        actions.setBackground(VoimaStyle.card(VoimaStyle.CARD, 22 * dp));
        actions.setPadding(8 * dp, 8 * dp, 8 * dp, 8 * dp);
        String[][] qas = {
            {"Thor Manager", "TOGGLE_HUD"},
            {"Screenshot", "SCREENSHOT"},
            {"Flush RAM", "ACTION ramboost"},
            {"Standby", "SHOW_STANDBY"}
        };
        for (int i = 0; i < qas.length; i++) {
            final String cmd = qas[i][1];
            TextView b = new TextView(getContext());
            b.setText(I18n.tr(qas[i][0]));
            b.setTextColor(VoimaStyle.TXT);
            b.setTextSize(12.5f);
            b.setGravity(Gravity.CENTER);
            b.setPadding(8 * dp, 11 * dp, 8 * dp, 11 * dp);
            b.setBackground(VoimaStyle.card(VoimaStyle.CHIP, 16 * dp));
            b.setDefaultFocusHighlightEnabled(false);
            b.setOnClickListener(v -> {
                v.performHapticFeedback(android.view.HapticFeedbackConstants.KEYBOARD_TAP);
                host.onQuickAction(cmd);
            });
            VoimaStyle.attachPressScale(b);
            LinearLayout.LayoutParams blp = new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f);
            if (i > 0) blp.leftMargin = 8 * dp;
            actions.addView(b, blp);
            qaBtns[i] = b;
        }
        root.addView(actions);

        setSelectedPage("home");
        setContentView(root);
    }

    private int lastSelAcc = 0;
    private int lastSelCard = 0;

    public void setSelectedPage(String id) {
        int acc = ThemeAcc.accent(getContext());
        if (id.equals(active) && acc == lastSelAcc && VoimaStyle.CARD == lastSelCard) return;
        active = id;
        lastSelAcc = acc;
        lastSelCard = VoimaStyle.CARD;
        int dp = Math.round(getContext().getResources().getDisplayMetrics().density);
        int activeBg = VoimaStyle.tintBg(VoimaStyle.CARD, acc, 0.24f);
        for (int i = 0; i < PAGES.length; i++) {
            LinearLayout t = tileViews[i];
            if (t == null) continue;
            boolean on = PAGES[i][0].equals(active);
            t.setBackground(VoimaStyle.card(on ? activeBg : VoimaStyle.CARD, 20 * dp));
            if (tileIcons[i] != null) tileIcons[i].setColor(on ? acc : VoimaStyle.MUTED);
            if (tileLabels[i] != null) tileLabels[i].setTextColor(on ? VoimaStyle.TXT : VoimaStyle.SUB);
        }
    }

    private void styleAynBtn() {
        if (aynBtn == null) return;
        int acc = ThemeAcc.accent(getContext());
        int dp = Math.round(getContext().getResources().getDisplayMetrics().density);
        aynBtn.setBackground(VoimaStyle.card(lastAyn ? VoimaStyle.tintBg(VoimaStyle.CARD, acc, 0.26f) : VoimaStyle.CHIP, 999 * dp));
        aynBtn.setTextColor(lastAyn ? acc : VoimaStyle.MUTED);
    }

    public void onThemeChanged() {
        int dp = Math.round(getContext().getResources().getDisplayMetrics().density);
        if (rootView != null) rootView.setBackgroundColor(VoimaStyle.BG);
        if (gaugeRow != null) gaugeRow.setBackground(VoimaStyle.card(VoimaStyle.CARD, 22 * dp));
        if (actionsRow != null) actionsRow.setBackground(VoimaStyle.card(VoimaStyle.CARD, 22 * dp));
        for (TextView b : qaBtns) {
            if (b != null) b.setBackground(VoimaStyle.card(VoimaStyle.CHIP, 16 * dp));
        }
        lastSelCard = 0;
        setSelectedPage(active);
        styleAynBtn();
    }

    public void update(JSONObject st) {
        if (st == null || gTemp == null) return;
        JSONObject cfg = st.optJSONObject("cfg");
        boolean ayn = cfg != null && "ayn".equals(cfg.optString("engine_mode", "thor"));
        if (aynBtn != null && ayn != lastAyn) {
            lastAyn = ayn;
            styleAynBtn();
        }
        int maxT = st.optInt("max_t", 0);
        int gpuM = st.optInt("gpu_mhz", 0);
        int gpuMax = Math.max(1, st.optInt("gpu_max", 680));
        int gpuBusy = st.optInt("gpu_busy", 0);
        int batP = st.optInt("bat_pct", 0);
        double batW = st.optDouble("bat_w", 0.0);
        boolean chg = st.optBoolean("bat_chg", false);
        int fanP = st.optInt("fan_pct", 0);
        int fanR = st.optInt("fan_rpm", 0);
        boolean ex = st.optBoolean("exclusive", false);
        double fps = st.optDouble("fps", 0.0);
        String gameName = st.optString("game", "");
        String bound = st.optString("bound", "");

        if (fps > 0.5 && !gameName.isEmpty()) {
            String bStr = bound.isEmpty() ? "" : " · " + I18n.boundLabel(bound);
            VoimaStyle.setTextIfChanged(statusTxt, String.format("%s · %.0f fps%s", gameName, fps, bStr));
            VoimaStyle.setTextColorIfChanged(statusTxt, VoimaStyle.GREEN);
        } else {
            VoimaStyle.setTextIfChanged(statusTxt, ex ? I18n.tr("Rust Engine Active") : I18n.tr("Rust Monitor (Standby)"));
            VoimaStyle.setTextColorIfChanged(statusTxt, ex ? VoimaStyle.GREEN : VoimaStyle.AMBER);
        }

        int tLim = 85;
        if (cfg != null) {
            try { tLim = Integer.parseInt(cfg.optString("temp_limit", "85").trim()); } catch (Exception ignored) { }
        }
        gTemp.setData((maxT - 30f) / Math.max(25f, tLim - 30f), maxT + "°",
                I18n.limitLabel(tLim), GaugeView.heatColor(maxT, 55, 72, Math.max(76, tLim - 3)));
        gGpu.setData(gpuM / (float) gpuMax, gpuM + "", I18n.busyLabel(gpuBusy), ThemeAcc.accent(getContext()));
        gBat.setData(batP / 100f, batP + "%", (chg ? "+" : "-") + String.format("%.1fW", batW),
                chg ? VoimaStyle.GREEN : (batP <= 15 ? VoimaStyle.RED : VoimaStyle.BLUE));
        gFan.setData(fanP / 100f, fanP + "%", fanR + " rpm", VoimaStyle.CYAN);
    }

    @Override
    public void onBackPressed() {
        host.onBack();
    }
}
