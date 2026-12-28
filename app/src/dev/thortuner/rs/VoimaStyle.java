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

// Voimathor-inspired soft tonal surface system for 120 FPS OLED rendering.
// Nested borderless rounded surfaces, crisp vector icons, press scale feedback, live FanCurveView.
final class VoimaStyle {
    static final int BG = 0xFF000000;
    static final int RAIL = 0xFF060608;
    static final int CARD = 0xFF121216;
    static final int CHIP = 0xFF1C1C23;
    static final int CIRCLE_OFF = 0xFF23232C;
    static final int HAIRLINE = 0x16FFFFFF;
    static final int TXT = 0xFFF4F4F8;
    static final int SUB = 0xFFB8B8C6;
    static final int MUTED = 0xFF8E8E9E;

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

    static int tintBg(int base, int accent, float alpha) {
        int br = Color.red(base), bg = Color.green(base), bb = Color.blue(base);
        int ar = Color.red(accent), ag = Color.green(accent), ab = Color.blue(accent);
        int r = Math.min(255, Math.round(br + (ar - br) * alpha));
        int g = Math.min(255, Math.round(bg + (ag - bg) * alpha));
        int b = Math.min(255, Math.round(bb + (ab - bb) * alpha));
        return Color.rgb(r, g, b);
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
            p.setStrokeWidth(Math.max(2f, s * 0.21f));
            fill.setColor(color);

            switch (id) {
                case "home":
                    path.reset();
                    path.moveTo(cx - s, cy - s * 0.05f);
                    path.lineTo(cx, cy - s * 0.88f);
                    path.lineTo(cx + s, cy - s * 0.05f);
                    cv.drawPath(path, p);
                    rf.set(cx - s * 0.62f, cy - s * 0.14f, cx + s * 0.62f, cy + s * 0.84f);
                    cv.drawRoundRect(rf, s * 0.18f, s * 0.18f, p);
                    break;
                case "display":
                case "bottom":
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
                case "sleep": // True crisp crescent moon + small star
                    path.reset();
                    path.moveTo(cx + s * 0.18f, cy - s * 0.86f);
                    path.cubicTo(cx - s * 0.66f, cy - s * 0.72f, cx - s * 0.84f, cy + s * 0.24f, cx - s * 0.14f, cy + s * 0.76f);
                    path.cubicTo(cx + s * 0.34f, cy + s * 1.02f, cx + s * 0.82f, cy + s * 0.62f, cx + s * 0.84f, cy + s * 0.26f);
                    path.cubicTo(cx + s * 0.28f, cy + s * 0.42f, cx - s * 0.18f, cy + s * 0.02f, cx - s * 0.06f, cy - s * 0.54f);
                    path.cubicTo(cx - s * 0.01f, cy - s * 0.70f, cx + s * 0.08f, cy - s * 0.80f, cx + s * 0.18f, cy - s * 0.86f);
                    path.close();
                    cv.drawPath(path, fill);
                    cv.drawCircle(cx + s * 0.58f, cy - s * 0.46f, s * 0.12f, fill);
                    break;
                case "lights": // Crisp lightbulb + base
                    cv.drawCircle(cx, cy - s * 0.24f, s * 0.56f, p);
                    cv.drawLine(cx - s * 0.28f, cy + s * 0.32f, cx - s * 0.22f, cy + s * 0.58f, p);
                    cv.drawLine(cx + s * 0.28f, cy + s * 0.32f, cx + s * 0.22f, cy + s * 0.58f, p);
                    cv.drawLine(cx - s * 0.26f, cy + s * 0.60f, cx + s * 0.26f, cy + s * 0.60f, p);
                    cv.drawLine(cx - s * 0.16f, cy + s * 0.86f, cx + s * 0.16f, cy + s * 0.86f, p);
                    break;
                case "system":
                default:
                    cv.drawCircle(cx, cy, s * 0.32f, p);
                    cv.drawCircle(cx, cy, s * 0.70f, p);
                    for (int i = 0; i < 6; i++) {
                        double a = i * Math.PI / 3.0;
                        cv.drawLine(
                                cx + (float) Math.cos(a) * s * 0.70f,
                                cy + (float) Math.sin(a) * s * 0.70f,
                                cx + (float) Math.cos(a) * s * 0.96f,
                                cy + (float) Math.sin(a) * s * 0.96f, p);
                    }
                    break;
            }
        }
    }

    // Voimathor power.png inspired live Rust PWM Fan Curve visualization.
    static final class FanCurveView extends View {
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

        private String profile = "cool";
        private int curTemp = 45;
        private int curFan = 0;
        private int tempLimit = 85;
        private int accent = 0xFFFF8A33;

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

        // Mirrors daemon Rust PWM curves (35°C..95°C -> fan %).
        private static int[][] pointsFor(String prof) {
            switch (prof) {
                case "off":      return new int[][]{{35,0},{60,0},{78,0},{86,55},{95,100}};
                case "quiet":    return new int[][]{{35,0},{58,20},{72,32},{82,52},{92,85}};
                case "balanced": return new int[][]{{35,0},{52,20},{66,38},{78,62},{90,95}};
                case "max":      return new int[][]{{35,70},{50,82},{65,92},{78,100},{95,100}};
                default:         return new int[][]{{35,0},{48,22},{62,48},{75,74},{88,100}}; // cool
            }
        }

        @Override
        protected void onDraw(Canvas cv) {
            float w = getWidth(), h = getHeight();
            if (w <= 20 || h <= 20) return;
            float padL = w * 0.08f, padR = w * 0.03f, padT = h * 0.12f, padB = h * 0.22f;
            float gw = w - padL - padR, gh = h - padT - padB;
            float minT = 35f, maxT = 95f;

            // Soft thermal background bands (cool / warm / hot)
            rf.set(padL, padT, padL + gw, padT + gh);
            zoneP.setColor(0xFF16161D);
            cv.drawRoundRect(rf, 16f, 16f, zoneP);
            float x72 = padL + gw * ((72f - minT) / (maxT - minT));
            float x85 = padL + gw * ((85f - minT) / (maxT - minT));
            zoneP.setColor(0x1434D399);
            cv.drawRect(padL, padT, x72, padT + gh, zoneP);
            zoneP.setColor(0x14FF9F0A);
            cv.drawRect(x72, padT, x85, padT + gh, zoneP);
            zoneP.setColor(0x18FF5A4F);
            cv.drawRect(x85, padT, padL + gw, padT + gh, zoneP);

            // Horizontal gridlines (0/50/100%) + axis labels
            lblP.setTextSize(Math.max(18f, h * 0.095f));
            lblP.setTextAlign(Paint.Align.RIGHT);
            for (int pct : new int[]{0, 50, 100}) {
                float y = padT + gh * (1f - pct / 100f);
                cv.drawLine(padL, y, padL + gw, y, gridP);
                cv.drawText(pct + "%", padL - 8f, y + lblP.getTextSize() * 0.35f, lblP);
            }
            lblP.setTextAlign(Paint.Align.CENTER);
            for (int deg : new int[]{40, 55, 70, 85}) {
                float x = padL + gw * ((deg - minT) / (maxT - minT));
                cv.drawText(deg + "°", x, padT + gh + lblP.getTextSize() * 1.25f, lblP);
            }

            // Temperature ceiling vertical dashed line
            float limX = padL + gw * (Math.max(0f, Math.min(1f, (tempLimit - minT) / (maxT - minT))));
            cv.drawLine(limX, padT, limX, padT + gh, dashP);

            // Curve path + translucent gradient fill
            int[][] pts = pointsFor(profile);
            linePath.reset();
            fillPath.reset();
            for (int i = 0; i < pts.length; i++) {
                float x = padL + gw * ((pts[i][0] - minT) / (maxT - minT));
                float y = padT + gh * (1f - pts[i][1] / 100f);
                if (i == 0) {
                    linePath.moveTo(x, y);
                    fillPath.moveTo(x, padT + gh);
                    fillPath.lineTo(x, y);
                } else {
                    linePath.lineTo(x, y);
                    fillPath.lineTo(x, y);
                }
            }
            float lastX = padL + gw * ((pts[pts.length - 1][0] - minT) / (maxT - minT));
            fillPath.lineTo(lastX, padT + gh);
            fillPath.close();

            fillP.setShader(new LinearGradient(0, padT, 0, padT + gh,
                    (accent & 0x00FFFFFF) | 0x44000000,
                    (accent & 0x00FFFFFF) | 0x04000000,
                    Shader.TileMode.CLAMP));
            cv.drawPath(fillPath, fillP);

            lineP.setColor(accent);
            cv.drawPath(linePath, lineP);

            // Control-point dots
            dotP.setColor(accent);
            for (int[] pt : pts) {
                float x = padL + gw * ((pt[0] - minT) / (maxT - minT));
                float y = padT + gh * (1f - pt[1] / 100f);
                cv.drawCircle(x, y, 7f, dotP);
                cv.drawCircle(x, y, 7f, dotRingP);
            }

            // Live operating point (amber glow dot + crosshair guides)
            float liveX = padL + gw * Math.max(0f, Math.min(1f, (curTemp - minT) / (maxT - minT)));
            float liveY = padT + gh * (1f - Math.max(0f, Math.min(100f, curFan)) / 100f);
            cv.drawLine(padL, liveY, liveX, liveY, dashP);
            cv.drawLine(liveX, liveY, liveX, padT + gh, dashP);
            dotP.setColor(0x44FF9F0A);
            cv.drawCircle(liveX, liveY, 17f, dotP);
            dotP.setColor(0xFFFF9F0A);
            cv.drawCircle(liveX, liveY, 8.5f, dotP);
        }
    }
}
