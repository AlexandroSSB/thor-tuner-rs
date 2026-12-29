package dev.thortuner.rs;

import android.content.Context;
import android.graphics.BlendMode;
import android.graphics.BlendModeColorFilter;
import android.graphics.Color;
import android.graphics.drawable.GradientDrawable;
import android.view.Gravity;
import android.view.HapticFeedbackConstants;
import android.view.View;
import android.view.ViewGroup;
import android.widget.LinearLayout;
import android.widget.SeekBar;
import android.widget.TextView;
import java.util.Locale;

// Reusable native OLED custom RGB + Hue stick-light color picker.
// Works crash-free inside both Activity (MainActivity) and Display 4 Overlay (ThorManagerView).
public final class ColorPickerView extends LinearLayout {
    public interface Listener {
        void onColor(String slotKey, String hex6, boolean finished);
    }

    public interface SlotResolver {
        String hexForSlot(String slotKey);
    }

    private static final int CARD2 = VoimaStyle.CARD2;
    private static final int BORDER = VoimaStyle.BORDER;
    private static final int TXT = VoimaStyle.TXT;
    private static final int MUTED = VoimaStyle.MUTED;

    private final Context c;
    private final int dp;
    private final Listener listener;
    private final String[] slotKeys;
    private final TextView[] slotBtns;

    private String activeSlot;
    private SlotResolver slotResolver;
    private int curR = 255, curG = 138, curB = 51;
    private boolean syncing = false;
    private long lastEmitMs = 0L;

    private View swatch;
    private GradientDrawable swatchBg;
    private TextView tvHex, tvR, tvG, tvB;
    private SeekBar sbHue, sbR, sbG, sbB;

    public ColorPickerView(Context ctx, String[] slotKeys, String[] slotLabels, String initialHex, Listener listener) {
        super(ctx);
        this.c = ctx;
        this.dp = Math.max(1, Math.round(ctx.getResources().getDisplayMetrics().density));
        this.listener = listener;
        this.slotKeys = slotKeys;
        this.slotBtns = new TextView[slotKeys.length];
        this.activeSlot = slotKeys[0];

        setOrientation(VERTICAL);
        setBackground(VoimaStyle.pill(0xFF0A0A0E, BORDER, 2, 12 * dp));
        setPadding(10 * dp, 8 * dp, 10 * dp, 8 * dp);

        // Optional slot selector (e.g. Left / Right / Cycle 3 / Cycle 4)
        if (slotKeys.length > 1) {
            LinearLayout sRow = new LinearLayout(c);
            sRow.setOrientation(HORIZONTAL);
            for (int i = 0; i < slotKeys.length; i++) {
                final int idx = i;
                TextView b = tv(I18n.tr(slotLabels[i]), 11, TXT, true);
                b.setGravity(Gravity.CENTER);
                b.setPadding(6 * dp, 6 * dp, 6 * dp, 6 * dp);
                b.setOnClickListener(v -> {
                    v.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP);
                    activeSlot = slotKeys[idx];
                    refreshSlotStyle();
                    if (slotResolver != null) {
                        String slotHex = slotResolver.hexForSlot(activeSlot);
                        if (slotHex != null && !slotHex.isEmpty()) setHex(slotHex);
                    }
                });
                LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
                if (i > 0) lp.leftMargin = 5 * dp;
                sRow.addView(b, lp);
                slotBtns[i] = b;
            }
            addView(sRow);
        }

        // Preview swatch + hex code + Hue rainbow bar
        LinearLayout top = new LinearLayout(c);
        top.setOrientation(HORIZONTAL);
        top.setGravity(Gravity.CENTER_VERTICAL);
        LinearLayout.LayoutParams tlp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        if (slotKeys.length > 1) tlp.topMargin = 8 * dp;

        swatch = new View(c);
        swatchBg = VoimaStyle.pill(VoimaStyle.ORANGE, 0xFFFFFFFF, 2, 17 * dp);
        swatch.setBackground(swatchBg);
        top.addView(swatch, new LinearLayout.LayoutParams(34 * dp, 34 * dp));

        tvHex = tv("#FF8A33", 13, TXT, true);
        tvHex.setPadding(10 * dp, 0, 10 * dp, 0);
        top.addView(tvHex);

        // Rainbow spectrum hue SeekBar
        sbHue = new SeekBar(c);
        sbHue.setMax(360);
        GradientDrawable rainbow = new GradientDrawable(
                GradientDrawable.Orientation.LEFT_RIGHT,
                new int[]{0xFFFF0000, 0xFFFFFF00, 0xFF00FF00, 0xFF00FFFF, 0xFF0000FF, 0xFFFF00FF, 0xFFFF0000});
        rainbow.setCornerRadius(6 * dp);
        sbHue.setProgressDrawable(rainbow);
        sbHue.getThumb().setColorFilter(new BlendModeColorFilter(0xFFFFFFFF, BlendMode.SRC_IN));
        sbHue.setOnSeekBarChangeListener(new SeekBar.OnSeekBarChangeListener() {
            @Override public void onProgressChanged(SeekBar s, int p, boolean fromUser) {
                if (!fromUser || syncing) return;
                int rgb = ThorCore.LOADED ? ThorCore.hsvToRgb(p, 1f, 1f) : Color.HSVToColor(new float[]{p, 1f, 1f});
                setRgbInternal(Color.red(rgb), Color.green(rgb), Color.blue(rgb), false);
                emit(false);
            }
            @Override public void onStartTrackingTouch(SeekBar s) { }
            @Override public void onStopTrackingTouch(SeekBar s) { emit(true); }
        });
        top.addView(sbHue, new LinearLayout.LayoutParams(0, 26 * dp, 1f));
        addView(top, tlp);

        // R, G, B fine sliders
        tvR = tv("255", 11, VoimaStyle.RED, true);
        tvG = tv("138", 11, VoimaStyle.GREEN, true);
        tvB = tv("51", 11, 0xFF4C90F0, true);
        sbR = channelRow("R", VoimaStyle.RED, tvR, (v, fin) -> { curR = v; syncPreview(true); emit(fin); });
        sbG = channelRow("G", VoimaStyle.GREEN, tvG, (v, fin) -> { curG = v; syncPreview(true); emit(fin); });
        sbB = channelRow("B", 0xFF4C90F0, tvB, (v, fin) -> { curB = v; syncPreview(true); emit(fin); });

        setHex(initialHex);
        refreshSlotStyle();
    }

    public String getActiveSlot() {
        return activeSlot;
    }

    public void setSlotResolver(SlotResolver resolver) {
        this.slotResolver = resolver;
    }

    public void setHex(String hex) {
        if (hex == null || hex.isEmpty() || "none".equalsIgnoreCase(hex)) return;
        try {
            int col = Integer.parseInt(hex.trim().replace("#", ""), 16);
            setRgbInternal((col >> 16) & 255, (col >> 8) & 255, col & 255, true);
        } catch (Throwable ignored) { }
    }

    private void setRgbInternal(int r, int g, int b, boolean updateHue) {
        syncing = true;
        curR = Math.max(0, Math.min(255, r));
        curG = Math.max(0, Math.min(255, g));
        curB = Math.max(0, Math.min(255, b));
        if (sbR != null) sbR.setProgress(curR);
        if (sbG != null) sbG.setProgress(curG);
        if (sbB != null) sbB.setProgress(curB);
        syncPreview(updateHue);
        syncing = false;
    }

    private void syncPreview(boolean updateHue) {
        int col = Color.rgb(curR, curG, curB);
        swatchBg.setColor(col);
        swatch.invalidate();
        VoimaStyle.setTextIfChanged(tvHex, String.format(Locale.US, "#%02X%02X%02X", curR, curG, curB));
        VoimaStyle.setTextIfChanged(tvR, String.valueOf(curR));
        VoimaStyle.setTextIfChanged(tvG, String.valueOf(curG));
        VoimaStyle.setTextIfChanged(tvB, String.valueOf(curB));
        if (updateHue && sbHue != null) {
            float hue = ThorCore.LOADED ? ThorCore.rgbToHue(curR, curG, curB) : 0f;
            sbHue.setProgress(Math.round(hue));
        }
    }

    private void emit(boolean fin) {
        long now = android.os.SystemClock.uptimeMillis();
        if (!fin && now - lastEmitMs < 110) return;
        lastEmitMs = now;
        String hex = String.format(Locale.US, "%02x%02x%02x", curR, curG, curB);
        listener.onColor(activeSlot, hex, fin);
    }

    private void refreshSlotStyle() {
        int acc = ThemeAcc.accent(c);
        int onAcc = ThemeAcc.onAccent();
        for (int i = 0; i < slotBtns.length; i++) {
            if (slotBtns[i] == null) continue;
            boolean on = slotKeys[i].equals(activeSlot);
            slotBtns[i].setBackground(VoimaStyle.pill(on ? acc : CARD2, on ? acc : BORDER, 2, 8 * dp));
            slotBtns[i].setTextColor(on ? onAcc : MUTED);
        }
    }

    private interface ChCb { void onVal(int v, boolean fin); }

    private SeekBar channelRow(String lbl, int col, TextView valTv, ChCb cb) {
        LinearLayout r = new LinearLayout(c);
        r.setOrientation(HORIZONTAL);
        r.setGravity(Gravity.CENTER_VERTICAL);
        LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        rlp.topMargin = 4 * dp;

        TextView l = tv(lbl, 11, col, true);
        l.setWidth(18 * dp);
        r.addView(l);

        SeekBar sb = new SeekBar(c);
        sb.setMax(255);
        sb.getProgressDrawable().setColorFilter(new BlendModeColorFilter(col, BlendMode.SRC_IN));
        sb.getThumb().setColorFilter(new BlendModeColorFilter(0xFFFFFFFF, BlendMode.SRC_IN));
        sb.setOnSeekBarChangeListener(new SeekBar.OnSeekBarChangeListener() {
            @Override public void onProgressChanged(SeekBar s, int p, boolean fromUser) {
                if (fromUser && !syncing) cb.onVal(p, false);
            }
            @Override public void onStartTrackingTouch(SeekBar s) { }
            @Override public void onStopTrackingTouch(SeekBar s) { cb.onVal(s.getProgress(), true); }
        });
        r.addView(sb, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));

        valTv.setWidth(32 * dp);
        valTv.setGravity(Gravity.END);
        r.addView(valTv);

        addView(r, rlp);
        return sb;
    }

    private TextView tv(String s, float sp, int col, boolean bold) {
        TextView t = new TextView(c);
        t.setText(s);
        t.setTextSize(sp);
        t.setTextColor(col);
        if (bold) t.getPaint().setFakeBoldText(true);
        return t;
    }
}
