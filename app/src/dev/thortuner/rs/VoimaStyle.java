package dev.thortuner.rs;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.DashPathEffect;
import android.graphics.LinearGradient;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.RectF;
import android.graphics.Shader;
import android.graphics.drawable.GradientDrawable;
import android.view.MotionEvent;
import android.view.View;
import android.widget.TextView;

// Voimathor-inspired soft tonal surface system for 120 FPS OLED rendering.
// Centralized palette tokens, shared crisp vector icons, zero-alloc live FanCurveView, and diff helpers.
final class VoimaStyle {
    static int BG = 0xFF000000;
    static int RAIL = 0xFF060608;
    static int CARD = 0xFF121216;
    static int CARD2 = 0xFF16161D;
    static int CHIP = 0xFF1C1C23;
    static final int CIRCLE_OFF = 0xFF23232C;
    static int BORDER = 0xFF282834;
    static final int BORDER_DIM = 0xFF3A3A46;
    static final int HAIRLINE = 0x16FFFFFF;
    static final int TXT = 0xFFF4F4F8;
    static final int SUB = 0xFFB8B8C6;
    static final int MUTED = 0xFF8E8E9E;

    static void applySurface(int bg, int rail, int card, int chip, int border) {
        BG = bg;
        RAIL = rail;
        CARD = card;
        CARD2 = tintBg(card, chip, 0.45f);
        CHIP = chip;
        BORDER = border;
    }

    static final int GREEN = 0xFF34D399;
    static final int AMBER = 0xFFFF9F0A;
    static final int ORANGE = 0xFFFF8A33;
    static final int RED = 0xFFFF5A4F;
    static final int RED_BG = 0xFF2A1818;
    static final int RED_TXT = 0xFFFFE4E4;
    static final int CYAN = 0xFF22C7E6;
    static final int BLUE = 0xFF3D8BFF;
    static final int PURPLE = 0xFFE040FB;

    static GradientDrawable card(int fill, float radiusPx) {
        GradientDrawable d = new GradientDrawable();
        d.setColor(fill);
        d.setCornerRadius(radiusPx);
        return d;
    }

    static GradientDrawable cardHairline(int fill, float radiusPx) {
        GradientDrawable d = new GradientDrawable();
        d.setColor(fill);
        d.setStroke(1, HAIRLINE);
        d.setCornerRadius(radiusPx);
        return d;
    }

    static GradientDrawable pill(int fill, int stroke, int strokePx, float radiusPx) {
        GradientDrawable d = new GradientDrawable();
        d.setColor(fill);
        if (strokePx > 0) d.setStroke(strokePx, stroke);
        d.setCornerRadius(radiusPx);
        return d;
    }

    static GradientDrawable circle(int fill) {
        GradientDrawable d = new GradientDrawable();
        d.setShape(GradientDrawable.OVAL);
        d.setColor(fill);
        return d;
    }

    static GradientDrawable circleRing(int fill, int stroke, int strokePx) {
        GradientDrawable d = new GradientDrawable();
        d.setShape(GradientDrawable.OVAL);
        d.setColor(fill);
        if (strokePx > 0) d.setStroke(strokePx, stroke);
        return d;
    }

    static int tintBg(int base, int accent, float alpha) {
        int br = Color.red(base), bg = Color.green(base), bb = Color.blue(base);
        int ar = Color.red(accent), ag = Color.green(accent), ab = Color.blue(accent);
        int r = Math.min(255, Math.round(br + (ar - br) * alpha));
        int g = Math.min(255, Math.round(bg + (ag - bg) * alpha));
        int b = Math.min(255, Math.round(bb + (ab - bb) * alpha));
        return Color.rgb(r, g, b);
    }

    // Avoids unnecessary TextView relayout/invalidation on 600 ms telemetry ticks.
    static void setTextIfChanged(TextView tv, CharSequence s) {
        if (tv == null) return;
        CharSequence cur = tv.getText();
        if (s == null) s = "";
        if (cur == null || !s.toString().contentEquals(cur)) {
            tv.setText(s);
        }
    }

    static void setTextColorIfChanged(TextView tv, int color) {
        if (tv != null && tv.getCurrentTextColor() != color) {
            tv.setTextColor(color);
        }
    }

    // Smooth 120 FPS spring-like tactile press scale without intercepting clicks.
    static void attachPressScale(View v) {
        v.setOnTouchListener((view, ev) -> {
            int a = ev.getActionMasked();
            if (a == MotionEvent.ACTION_DOWN) {
                view.animate().scaleX(0.94f).scaleY(0.94f).setDuration(75).start();
            } else if (a == MotionEvent.ACTION_UP || a == MotionEvent.ACTION_CANCEL) {
                view.animate().scaleX(1f).scaleY(1f).setDuration(130).start();
            }
            return false;
        });
    }

    // Shared crisp crescent moon vector (used by NavIcon "sleep" and OdinWidgets "night").
    static void drawCrescentMoon(Canvas cv, Path path, Paint fill, float cx, float cy, float s, boolean withStar) {
        path.reset();
        path.moveTo(cx + s * 0.18f, cy - s * 0.84f);
        path.cubicTo(cx - s * 0.66f, cy - s * 0.70f, cx - s * 0.84f, cy + s * 0.24f, cx - s * 0.14f, cy + s * 0.76f);
        path.cubicTo(cx + s * 0.34f, cy + s * 1.00f, cx + s * 0.82f, cy + s * 0.62f, cx + s * 0.84f, cy + s * 0.26f);
        path.cubicTo(cx + s * 0.28f, cy + s * 0.42f, cx - s * 0.18f, cy + s * 0.02f, cx - s * 0.06f, cy - s * 0.52f);
        path.cubicTo(cx - s * 0.01f, cy - s * 0.68f, cx + s * 0.08f, cy - s * 0.78f, cx + s * 0.18f, cy - s * 0.84f);
        path.close();
        cv.drawPath(path, fill);
        if (withStar) {
            cv.drawCircle(cx + s * 0.58f, cy - s * 0.46f, s * 0.12f, fill);
        }
    }

    // Shared crisp 6-tooth gear vector (used by NavIcon "system" and OdinWidgets "dock_adv").
    static void drawGear(Canvas cv, Paint stroke, float cx, float cy, float s) {
        cv.drawCircle(cx, cy, s * 0.32f, stroke);
        cv.drawCircle(cx, cy, s * 0.68f, stroke);
        for (int i = 0; i < 6; i++) {
            double a = i * Math.PI / 3.0;
            float cos = (float) Math.cos(a), sin = (float) Math.sin(a);
            cv.drawLine(cx + cos * s * 0.68f, cy + sin * s * 0.68f,
                    cx + cos * s * 0.94f, cy + sin * s * 0.94f, stroke);
        }
    }

    // Crisp minimalist vector icons for the 7 Voimathor tabs.
    static final class NavIcon extends View {
        private final String id;
        private final Paint p = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint fill = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final RectF rf = new RectF();
        private final Path path = new Path();
        private int color = MUTED;

        NavIcon(Context ctx, String id) {
            super(ctx);
            this.id = id;
            p.setStyle(Paint.Style.STROKE);
            p.setStrokeCap(Paint.Cap.ROUND);
            p.setStrokeJoin(Paint.Join.ROUND);
            fill.setStyle(Paint.Style.FILL);
        }

        void setColor(int c) {
            if (color == c) return;
            color = c;
            invalidate();
        }

        @Override
        protected void onDraw(Canvas cv) {
            float w = getWidth(), h = getHeight();
            float s = Math.min(w, h) * 0.42f;
            if (s <= 1f) return;
            float cx = w * 0.5f, cy = h * 0.5f;
            p.setColor(color);
            p.setStrokeWidth(Math.max(2f, s * 0.20f));
            fill.setColor(color);

            switch (id) {
                case "home":
                    // Seamless pitched roof + open U-walls (no bar cutting across roof) + doorway
                    path.reset();
                    path.moveTo(cx - s * 0.92f, cy - s * 0.08f);
                    path.lineTo(cx, cy - s * 0.88f);
                    path.lineTo(cx + s * 0.92f, cy - s * 0.08f);
                    cv.drawPath(path, p);
                    path.reset();
                    path.moveTo(cx - s * 0.66f, cy - s * 0.24f);
                    path.lineTo(cx - s * 0.66f, cy + s * 0.78f);
                    path.lineTo(cx + s * 0.66f, cy + s * 0.78f);
                    path.lineTo(cx + s * 0.66f, cy - s * 0.24f);
                    cv.drawPath(path, p);
                    rf.set(cx - s * 0.22f, cy + s * 0.22f, cx + s * 0.22f, cy + s * 0.78f);
                    cv.drawRoundRect(rf, s * 0.10f, s * 0.10f, fill);
                    break;
                case "display":
                    rf.set(cx - s * 0.80f, cy - s * 0.84f, cx + s * 0.80f, cy - s * 0.10f);
                    cv.drawRoundRect(rf, s * 0.22f, s * 0.22f, p);
                    rf.set(cx - s * 0.80f, cy + s * 0.14f, cx + s * 0.80f, cy + s * 0.84f);
                    cv.drawRoundRect(rf, s * 0.22f, s * 0.22f, fill);
                    break;
                case "power":
                    path.reset();
                    path.moveTo(cx + s * 0.16f, cy - s * 0.92f);
                    path.lineTo(cx - s * 0.54f, cy + s * 0.08f);
                    path.lineTo(cx + s * 0.06f, cy + s * 0.08f);
                    path.lineTo(cx - s * 0.16f, cy + s * 0.92f);
                    path.lineTo(cx + s * 0.54f, cy - s * 0.08f);
                    path.lineTo(cx - s * 0.06f, cy - s * 0.08f);
                    path.close();
                    cv.drawPath(path, fill);
                    break;
                case "capture":
                    rf.set(cx - s * 0.88f, cy - s * 0.54f, cx + s * 0.42f, cy + s * 0.54f);
                    cv.drawRoundRect(rf, s * 0.24f, s * 0.24f, p);
                    path.reset();
                    path.moveTo(cx + s * 0.44f, cy - s * 0.18f);
                    path.lineTo(cx + s * 0.90f, cy - s * 0.48f);
                    path.lineTo(cx + s * 0.90f, cy + s * 0.48f);
                    path.lineTo(cx + s * 0.44f, cy + s * 0.18f);
                    path.close();
                    cv.drawPath(path, fill);
                    break;
                case "sleep":
                    drawCrescentMoon(cv, path, fill, cx, cy, s, true);
                    break;
                case "lights":
                    // Open bulb arc joining cleanly to tapered neck + screw base
                    rf.set(cx - s * 0.56f, cy - s * 0.84f, cx + s * 0.56f, cy + s * 0.28f);
                    cv.drawArc(rf, 132f, 276f, false, p);
                    cv.drawLine(cx - s * 0.37f, cy + s * 0.14f, cx - s * 0.26f, cy + s * 0.52f, p);
                    cv.drawLine(cx + s * 0.37f, cy + s * 0.14f, cx + s * 0.26f, cy + s * 0.52f, p);
                    cv.drawLine(cx - s * 0.26f, cy + s * 0.56f, cx + s * 0.26f, cy + s * 0.56f, p);
                    cv.drawLine(cx - s * 0.16f, cy + s * 0.84f, cx + s * 0.16f, cy + s * 0.84f, p);
                    break;
                case "system":
                default:
                    drawGear(cv, p, cx, cy, s);
                    break;
            }
        }
    }

    // Zero-allocation live Rust PWM Fan Curve visualization matching daemon/src/governor.rs 1:1.
    static final class FanCurveView extends View {
        private static final int[] GRID_PCTS = {0, 50, 100};
        private static final int[] GRID_DEGS = {40, 55, 70, 85};

        private final Paint zoneP = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint gridP = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint lineP = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint fillP = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint dotP = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint dotRingP = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint dashP = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint lblP = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Path linePath = new Path();
        private final Path fillPath = new Path();
        private final RectF rf = new RectF();
        private final float[] ptT = new float[4];
        private final float[] ptPct = new float[4];

        private String profile = "cool";
        private int curTemp = 45;
        private int curFan = 0;
        private int tempLimit = 85;
        private int accent = ORANGE;
        private float cachedTop = -1f, cachedH = -1f;
        private int cachedAcc = 0;

        FanCurveView(Context ctx) {
            super(ctx);
            setDefaultFocusHighlightEnabled(false);
            gridP.setColor(0x18FFFFFF);
            gridP.setStrokeWidth(1.5f);

            lineP.setStyle(Paint.Style.STROKE);
            lineP.setStrokeWidth(4.5f);
            lineP.setStrokeCap(Paint.Cap.ROUND);
            lineP.setStrokeJoin(Paint.Join.ROUND);

            dotP.setStyle(Paint.Style.FILL);
            dotRingP.setStyle(Paint.Style.STROKE);
            dotRingP.setStrokeWidth(3.5f);
            dotRingP.setColor(0xFFFFFFFF);

            dashP.setStyle(Paint.Style.STROKE);
            dashP.setStrokeWidth(2.2f);
            dashP.setColor(0x88FF9F0A);
            dashP.setPathEffect(new DashPathEffect(new float[]{8f, 7f}, 0f));

            lblP.setColor(MUTED);
            lblP.setTextSize(26f);
        }

        void setState(String prof, int temp, int fan, int lim, int acc) {
            if (prof == null) prof = "cool";
            if (prof.equals(profile) && temp == curTemp && fan == curFan && lim == tempLimit && acc == accent) return;
            profile = prof;
            curTemp = temp;
            curFan = fan;
            tempLimit = lim;
            accent = acc;
            invalidate();
        }

        // Mirrors daemon/src/governor.rs PWM curves (FAN_MIN=7%, FAN_MAX=100%, emergency at limit-2).
        private int fillCurvePoints() {
            float emerg = Math.max(60f, Math.min(93f, tempLimit - 2f));
            switch (profile) {
                case "off":
                    ptT[0] = 35f;   ptPct[0] = 0f;
                    ptT[1] = emerg; ptPct[1] = 0f;
                    ptT[2] = emerg + 1f; ptPct[2] = 100f;
                    ptT[3] = 95f;   ptPct[3] = 100f;
                    return 4;
                case "max":
                    ptT[0] = 35f; ptPct[0] = 100f;
                    ptT[1] = 65f; ptPct[1] = 100f;
                    ptT[2] = 95f; ptPct[2] = 100f;
                    return 3;
                default: {
                    float lo, hi;
                    if ("cool".equals(profile)) { lo = 45f; hi = 72f; }
                    else if ("balanced".equals(profile)) { lo = 50f; hi = 78f; }
                    else { lo = 55f; hi = 82f; } // quiet
                    hi = Math.min(hi, Math.max(lo + 5f, tempLimit - 3f));
                    ptT[0] = 35f; ptPct[0] = 7f;
                    ptT[1] = lo;  ptPct[1] = 7f;
                    ptT[2] = hi;  ptPct[2] = 100f;
                    ptT[3] = 95f; ptPct[3] = 100f;
                    return 4;
                }
            }
        }

        @Override
        protected void onDraw(Canvas cv) {
            float w = getWidth(), h = getHeight();
            if (w <= 20 || h <= 20) return;
            float padL = w * 0.08f, padR = w * 0.03f, padT = h * 0.12f, padB = h * 0.22f;
            float gw = w - padL - padR, gh = h - padT - padB;
            float minT = 35f, maxT = 95f;

            rf.set(padL, padT, padL + gw, padT + gh);
            zoneP.setColor(CARD2);
            cv.drawRoundRect(rf, 16f, 16f, zoneP);
            float x72 = padL + gw * ((72f - minT) / (maxT - minT));
            float x85 = padL + gw * ((85f - minT) / (maxT - minT));
            zoneP.setColor(0x1434D399);
            cv.drawRect(padL, padT, x72, padT + gh, zoneP);
            zoneP.setColor(0x14FF9F0A);
            cv.drawRect(x72, padT, x85, padT + gh, zoneP);
            zoneP.setColor(0x18FF5A4F);
            cv.drawRect(x85, padT, padL + gw, padT + gh, zoneP);

            lblP.setTextSize(Math.max(18f, h * 0.095f));
            lblP.setTextAlign(Paint.Align.RIGHT);
            for (int pct : GRID_PCTS) {
                float y = padT + gh * (1f - pct / 100f);
                cv.drawLine(padL, y, padL + gw, y, gridP);
                cv.drawText(pct + "%", padL - 8f, y + lblP.getTextSize() * 0.35f, lblP);
            }
            lblP.setTextAlign(Paint.Align.CENTER);
            for (int deg : GRID_DEGS) {
                float x = padL + gw * ((deg - minT) / (maxT - minT));
                cv.drawText(deg + "°", x, padT + gh + lblP.getTextSize() * 1.25f, lblP);
            }

            float limX = padL + gw * Math.max(0f, Math.min(1f, (tempLimit - minT) / (maxT - minT)));
            cv.drawLine(limX, padT, limX, padT + gh, dashP);

            int n = fillCurvePoints();
            linePath.reset();
            fillPath.reset();
            float lastX = padL;
            for (int i = 0; i < n; i++) {
                float x = padL + gw * ((ptT[i] - minT) / (maxT - minT));
                float y = padT + gh * (1f - ptPct[i] / 100f);
                if (i == 0) {
                    linePath.moveTo(x, y);
                    fillPath.moveTo(x, padT + gh);
                    fillPath.lineTo(x, y);
                } else {
                    linePath.lineTo(x, y);
                    fillPath.lineTo(x, y);
                }
                lastX = x;
            }
            fillPath.lineTo(lastX, padT + gh);
            fillPath.close();

            if (cachedTop != padT || cachedH != gh || cachedAcc != accent) {
                cachedTop = padT;
                cachedH = gh;
                cachedAcc = accent;
                fillP.setShader(new LinearGradient(0, padT, 0, padT + gh,
                        (accent & 0x00FFFFFF) | 0x44000000,
                        (accent & 0x00FFFFFF) | 0x04000000,
                        Shader.TileMode.CLAMP));
            }
            cv.drawPath(fillPath, fillP);

            lineP.setColor(accent);
            cv.drawPath(linePath, lineP);

            dotP.setColor(accent);
            for (int i = 0; i < n; i++) {
                float x = padL + gw * ((ptT[i] - minT) / (maxT - minT));
                float y = padT + gh * (1f - ptPct[i] / 100f);
                cv.drawCircle(x, y, 7f, dotP);
                cv.drawCircle(x, y, 7f, dotRingP);
            }

            float liveX = padL + gw * Math.max(0f, Math.min(1f, (curTemp - minT) / (maxT - minT)));
            float liveY = padT + gh * (1f - Math.max(0f, Math.min(100f, curFan)) / 100f);
            cv.drawLine(padL, liveY, liveX, liveY, dashP);
            cv.drawLine(liveX, liveY, liveX, padT + gh, dashP);
            dotP.setColor(0x44FF9F0A);
            cv.drawCircle(liveX, liveY, 17f, dotP);
            dotP.setColor(AMBER);
            cv.drawCircle(liveX, liveY, 8.5f, dotP);
        }
    }
}
