package dev.thortuner.rs;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.RectF;
import android.view.View;

// Hardware-accelerated 120 FPS AYN-style vector icon badges and color-coded mini telemetry rings.
final class OdinWidgets {

    // Crisp thin-stroke mini circular telemetry ring (CPU pink, GPU cyan, PWR amber, RAM green)
    static final class MiniRing extends View {
        private final Paint track = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint arc = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint lblP = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint valP = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint unitP = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final RectF oval = new RectF();

        private final String label;
        private final String unit;
        private String value = "--";
        private float frac = 0f;

        MiniRing(Context ctx, String label, String unit, int color) {
            super(ctx);
            this.label = label;
            this.unit = unit;
            setDefaultFocusHighlightEnabled(false);

            track.setStyle(Paint.Style.STROKE);
            track.setColor(VoimaStyle.BORDER);
            track.setStrokeCap(Paint.Cap.ROUND);

            arc.setStyle(Paint.Style.STROKE);
            arc.setColor(color);
            arc.setStrokeCap(Paint.Cap.ROUND);

            lblP.setColor(VoimaStyle.MUTED);
            lblP.setTextAlign(Paint.Align.CENTER);

            valP.setColor(VoimaStyle.TXT);
            valP.setTextAlign(Paint.Align.CENTER);
            valP.setFakeBoldText(true);

            unitP.setColor(VoimaStyle.MUTED);
            unitP.setTextAlign(Paint.Align.CENTER);
        }

        void setData(float f, String v) {
            f = Math.max(0.05f, Math.min(1f, f));
            if (Math.abs(f - frac) < 0.01f && value.equals(v)) return;
            frac = f;
            value = v;
            invalidate();
        }

        @Override
        protected void onDraw(Canvas cv) {
            float w = getWidth(), h = getHeight();
            float d = Math.min(w, h) * 0.90f;
            if (d <= 4f) return;
            float sw = Math.max(5f, d * 0.068f);
            track.setStrokeWidth(sw);
            arc.setStrokeWidth(sw);
            float cx = w * 0.5f, cy = h * 0.5f;
            float r = (d - sw) * 0.5f;
            oval.set(cx - r, cy - r, cx + r, cy + r);

            cv.drawOval(oval, track);
            cv.drawArc(oval, -90f, 360f * frac, false, arc);

            lblP.setTextSize(d * 0.145f);
            cv.drawText(label, cx, cy - d * 0.16f, lblP);

            float vSize = value.length() > 4 ? d * 0.21f : d * 0.24f;
            valP.setTextSize(vSize);
            cv.drawText(value, cx, cy + vSize * 0.36f, valP);

            unitP.setTextSize(d * 0.135f);
            cv.drawText(unit, cx, cy + d * 0.31f, unitP);
        }
    }

    // Crisp vector icon inside a tonal circular badge (zero per-frame allocations or JNI calls)
    static final class IconBadge extends View {
        private final String icon;
        private final boolean compact;
        private boolean active = false;
        private int accent = VoimaStyle.ORANGE;
        private int fgColor;
        private final Paint bgP = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint strokeP = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint fillP = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final RectF rf = new RectF();
        private final Path path = new Path();

        IconBadge(Context ctx, String icon, boolean compact) {
            super(ctx);
            this.icon = icon;
            this.compact = compact;
            setDefaultFocusHighlightEnabled(false);

            bgP.setStyle(Paint.Style.FILL);
            strokeP.setStyle(Paint.Style.STROKE);
            strokeP.setStrokeCap(Paint.Cap.ROUND);
            strokeP.setStrokeJoin(Paint.Join.ROUND);
            fillP.setStyle(Paint.Style.FILL);
            fgColor = resolveFg();
        }

        private int resolveFg() {
            if (compact) return VoimaStyle.SUB;
            if (active) return ThorCore.LOADED ? ThorCore.onAccentColor(accent) : 0xFFFFFFFF;
            return 0xFFDADAE6;
        }

        void setState(boolean on, int acc) {
            if (active == on && accent == acc) return;
            active = on;
            accent = acc;
            fgColor = resolveFg();
            invalidate();
        }

        @Override
        protected void onDraw(Canvas cv) {
            float w = getWidth(), h = getHeight();
            float d = Math.min(w, h);
            if (d <= 4f) return;
            float cx = w * 0.5f, cy = h * 0.5f;

            if (!compact) {
                bgP.setColor(active ? accent : VoimaStyle.CIRCLE_OFF);
                cv.drawCircle(cx, cy, d * 0.432f, bgP);
            }

            float s = compact ? d * 0.38f : d * 0.25f;
            strokeP.setColor(fgColor);
            strokeP.setStrokeWidth(Math.max(2.2f, s * 0.145f));
            fillP.setColor(fgColor);

            drawGlyph(cv, cx, cy, s);
        }

        private void drawGlyph(Canvas cv, float cx, float cy, float s) {
            switch (icon) {
                case "focus":
                    cv.drawCircle(cx, cy, s * 0.85f, strokeP);
                    cv.drawLine(cx, cy - s * 0.85f, cx, cy - s * 0.45f, strokeP);
                    cv.drawLine(cx, cy + s * 0.45f, cx, cy + s * 0.85f, strokeP);
                    cv.drawLine(cx - s * 0.85f, cy, cx - s * 0.45f, cy, strokeP);
                    cv.drawLine(cx + s * 0.45f, cy, cx + s * 0.85f, cy, strokeP);
                    cv.drawCircle(cx, cy, s * 0.18f, fillP);
                    break;
                case "hz":
                    rf.set(cx - s * 0.84f, cy - s * 0.72f, cx + s * 0.84f, cy + s * 0.96f);
                    cv.drawArc(rf, 165f, 210f, false, strokeP);
                    cv.drawLine(cx, cy + s * 0.18f, cx + s * 0.46f, cy - s * 0.34f, strokeP);
                    cv.drawCircle(cx, cy + s * 0.18f, s * 0.15f, fillP);
                    break;
                case "perf": {
                    rf.set(cx - s * 0.55f, cy - s * 0.55f, cx + s * 0.55f, cy + s * 0.55f);
                    cv.drawRoundRect(rf, s * 0.18f, s * 0.18f, strokeP);
                    float o = s * 0.30f, p0 = s * 0.55f, p1 = s * 0.88f;
                    cv.drawLine(cx - o, cy - p0, cx - o, cy - p1, strokeP);
                    cv.drawLine(cx + o, cy - p0, cx + o, cy - p1, strokeP);
                    cv.drawLine(cx - o, cy + p0, cx - o, cy + p1, strokeP);
                    cv.drawLine(cx + o, cy + p0, cx + o, cy + p1, strokeP);
                    cv.drawLine(cx - p0, cy - o, cx - p1, cy - o, strokeP);
                    cv.drawLine(cx - p0, cy + o, cx - p1, cy + o, strokeP);
                    cv.drawLine(cx + p0, cy - o, cx + p1, cy - o, strokeP);
                    cv.drawLine(cx + p0, cy + o, cx + p1, cy + o, strokeP);
                    break;
                }
                case "fan":
                    cv.drawCircle(cx, cy, s * 0.20f, fillP);
                    for (int i = 0; i < 4; i++) {
                        cv.save();
                        cv.rotate(i * 90f, cx, cy);
                        rf.set(cx - s * 0.22f, cy - s * 0.88f, cx + s * 0.36f, cy - s * 0.14f);
                        cv.drawArc(rf, -110f, 190f, false, strokeP);
                        cv.restore();
                    }
                    break;
                case "ram":
                    cv.drawLine(cx - s * 0.78f, cy - s * 0.46f, cx + s * 0.78f, cy - s * 0.46f, strokeP);
                    cv.drawLine(cx - s * 0.28f, cy - s * 0.78f, cx + s * 0.28f, cy - s * 0.78f, strokeP);
                    cv.drawLine(cx - s * 0.28f, cy - s * 0.78f, cx - s * 0.28f, cy - s * 0.46f, strokeP);
                    cv.drawLine(cx + s * 0.28f, cy - s * 0.78f, cx + s * 0.28f, cy - s * 0.46f, strokeP);
                    path.reset();
                    path.moveTo(cx - s * 0.62f, cy - s * 0.46f);
                    path.lineTo(cx - s * 0.50f, cy + s * 0.74f);
                    path.lineTo(cx + s * 0.50f, cy + s * 0.74f);
                    path.lineTo(cx + s * 0.62f, cy - s * 0.46f);
                    cv.drawPath(path, strokeP);
                    cv.drawLine(cx - s * 0.20f, cy - s * 0.14f, cx - s * 0.16f, cy + s * 0.44f, strokeP);
                    cv.drawLine(cx + s * 0.20f, cy - s * 0.14f, cx + s * 0.16f, cy + s * 0.44f, strokeP);
                    break;
                case "pad":
                    rf.set(cx - s * 0.88f, cy - s * 0.52f, cx + s * 0.88f, cy + s * 0.56f);
                    cv.drawRoundRect(rf, s * 0.36f, s * 0.36f, strokeP);
                    cv.drawLine(cx - s * 0.45f, cy - s * 0.20f, cx - s * 0.45f, cy + s * 0.24f, strokeP);
                    cv.drawLine(cx - s * 0.67f, cy + s * 0.02f, cx - s * 0.23f, cy + s * 0.02f, strokeP);
                    cv.drawCircle(cx + s * 0.34f, cy - s * 0.10f, s * 0.10f, fillP);
                    cv.drawCircle(cx + s * 0.54f, cy + s * 0.12f, s * 0.10f, fillP);
                    break;
                case "blk_bot":
                    rf.set(cx - s * 0.72f, cy - s * 0.82f, cx + s * 0.72f, cy - s * 0.08f);
                    cv.drawRoundRect(rf, s * 0.16f, s * 0.16f, strokeP);
                    rf.set(cx - s * 0.60f, cy + s * 0.12f, cx + s * 0.60f, cy + s * 0.82f);
                    cv.drawRoundRect(rf, s * 0.16f, s * 0.16f, strokeP);
                    cv.drawLine(cx - s * 0.36f, cy + s * 0.28f, cx + s * 0.36f, cy + s * 0.66f, strokeP);
                    break;
                case "blk_top":
                    rf.set(cx - s * 0.72f, cy - s * 0.82f, cx + s * 0.72f, cy - s * 0.08f);
                    cv.drawRoundRect(rf, s * 0.16f, s * 0.16f, strokeP);
                    cv.drawLine(cx - s * 0.44f, cy - s * 0.64f, cx + s * 0.44f, cy - s * 0.26f, strokeP);
                    rf.set(cx - s * 0.60f, cy + s * 0.12f, cx + s * 0.60f, cy + s * 0.82f);
                    cv.drawRoundRect(rf, s * 0.16f, s * 0.16f, strokeP);
                    break;
                case "led":
                    cv.drawCircle(cx, cy - s * 0.26f, s * 0.34f, strokeP);
                    cv.drawLine(cx, cy + s * 0.08f, cx, cy + s * 0.50f, strokeP);
                    rf.set(cx - s * 0.68f, cy + s * 0.48f, cx + s * 0.68f, cy + s * 0.82f);
                    cv.drawRoundRect(rf, s * 0.16f, s * 0.16f, strokeP);
                    cv.drawLine(cx - s * 0.74f, cy - s * 0.58f, cx - s * 0.56f, cy - s * 0.44f, strokeP);
                    cv.drawLine(cx + s * 0.74f, cy - s * 0.58f, cx + s * 0.56f, cy - s * 0.44f, strokeP);
                    cv.drawLine(cx, cy - s * 0.90f, cx, cy - s * 0.74f, strokeP);
                    break;
                case "wifi":
                    cv.drawCircle(cx, cy + s * 0.58f, s * 0.13f, fillP);
                    rf.set(cx - s * 0.45f, cy + s * 0.12f, cx + s * 0.45f, cy + s * 0.98f);
                    cv.drawArc(rf, -135f, 90f, false, strokeP);
                    rf.set(cx - s * 0.85f, cy - s * 0.28f, cx + s * 0.85f, cy + s * 1.38f);
                    cv.drawArc(rf, -135f, 90f, false, strokeP);
                    break;
                case "bt":
                    path.reset();
                    path.moveTo(cx - s * 0.35f, cy - s * 0.35f);
                    path.lineTo(cx + s * 0.38f, cy + s * 0.35f);
                    path.lineTo(cx, cy + s * 0.78f);
                    path.lineTo(cx, cy - s * 0.78f);
                    path.lineTo(cx + s * 0.38f, cy - s * 0.35f);
                    path.lineTo(cx - s * 0.35f, cy + s * 0.35f);
                    cv.drawPath(path, strokeP);
                    break;
                case "shot":
                    rf.set(cx - s * 0.80f, cy - s * 0.45f, cx + s * 0.80f, cy + s * 0.65f);
                    cv.drawRoundRect(rf, s * 0.18f, s * 0.18f, strokeP);
                    cv.drawCircle(cx, cy + s * 0.10f, s * 0.28f, strokeP);
                    cv.drawLine(cx - s * 0.30f, cy - s * 0.45f, cx - s * 0.18f, cy - s * 0.68f, strokeP);
                    cv.drawLine(cx - s * 0.18f, cy - s * 0.68f, cx + s * 0.18f, cy - s * 0.68f, strokeP);
                    cv.drawLine(cx + s * 0.18f, cy - s * 0.68f, cx + s * 0.30f, cy - s * 0.45f, strokeP);
                    break;
                case "clip":
                    cv.drawCircle(cx, cy, s * 0.78f, strokeP);
                    cv.drawCircle(cx, cy, s * 0.34f, fillP);
                    break;
                case "night":
                    VoimaStyle.drawCrescentMoon(cv, path, fillP, cx, cy, s, false);
                    break;
                case "xhair":
                    cv.drawCircle(cx, cy, s * 0.56f, strokeP);
                    cv.drawLine(cx - s * 0.90f, cy, cx - s * 0.30f, cy, strokeP);
                    cv.drawLine(cx + s * 0.30f, cy, cx + s * 0.90f, cy, strokeP);
                    cv.drawLine(cx, cy - s * 0.90f, cx, cy - s * 0.30f, strokeP);
                    cv.drawLine(cx, cy + s * 0.30f, cx, cy + s * 0.90f, strokeP);
                    break;
                case "dsp":
                    path.reset();
                    path.moveTo(cx - s * 0.65f, cy - s * 0.26f);
                    path.lineTo(cx - s * 0.25f, cy - s * 0.26f);
                    path.lineTo(cx + s * 0.12f, cy - s * 0.62f);
                    path.lineTo(cx + s * 0.12f, cy + s * 0.62f);
                    path.lineTo(cx - s * 0.25f, cy + s * 0.26f);
                    path.lineTo(cx - s * 0.65f, cy + s * 0.26f);
                    path.close();
                    cv.drawPath(path, strokeP);
                    rf.set(cx + s * 0.08f, cy - s * 0.40f, cx + s * 0.56f, cy + s * 0.40f);
                    cv.drawArc(rf, -45f, 90f, false, strokeP);
                    rf.set(cx + s * 0.20f, cy - s * 0.68f, cx + s * 0.85f, cy + s * 0.68f);
                    cv.drawArc(rf, -45f, 90f, false, strokeP);
                    break;
                case "standby":
                    cv.drawCircle(cx, cy, s * 0.78f, strokeP);
                    cv.drawLine(cx, cy, cx, cy - s * 0.45f, strokeP);
                    cv.drawLine(cx, cy, cx + s * 0.35f, cy + s * 0.20f, strokeP);
                    break;
                case "temp_sm":
                    cv.drawCircle(cx, cy + s * 0.50f, s * 0.30f, strokeP);
                    cv.drawCircle(cx, cy + s * 0.50f, s * 0.14f, fillP);
                    cv.drawLine(cx, cy - s * 0.78f, cx, cy + s * 0.20f, strokeP);
                    break;
                case "dock_home":
                    rf.set(cx - s * 0.68f, cy - s * 0.78f, cx + s * 0.68f, cy - s * 0.10f);
                    cv.drawRoundRect(rf, s * 0.18f, s * 0.18f, strokeP);
                    rf.set(cx - s * 0.68f, cy + s * 0.12f, cx + s * 0.68f, cy + s * 0.78f);
                    cv.drawRoundRect(rf, s * 0.18f, s * 0.18f, strokeP);
                    break;
                case "dock_bri": {
                    float y0 = cy - s * 0.56f, y1 = cy, y2 = cy + s * 0.56f;
                    cv.drawLine(cx - s * 0.80f, y0, cx + s * 0.80f, y0, strokeP);
                    cv.drawLine(cx - s * 0.80f, y1, cx + s * 0.80f, y1, strokeP);
                    cv.drawLine(cx - s * 0.80f, y2, cx + s * 0.80f, y2, strokeP);
                    cv.drawCircle(cx - s * 0.25f, y0, s * 0.20f, fillP);
                    cv.drawCircle(cx + s * 0.30f, y1, s * 0.20f, fillP);
                    cv.drawCircle(cx - s * 0.05f, y2, s * 0.20f, fillP);
                    break;
                }
                case "direct_pwr":
                    rf.set(cx - s * 0.20f, cy - s * 0.52f, cx + s * 0.56f, cy + s * 0.26f);
                    cv.drawRoundRect(rf, s * 0.16f, s * 0.16f, strokeP);
                    cv.drawLine(cx + s * 0.56f, cy - s * 0.28f, cx + s * 0.86f, cy - s * 0.28f, strokeP);
                    cv.drawLine(cx + s * 0.56f, cy + s * 0.04f, cx + s * 0.86f, cy + s * 0.04f, strokeP);
                    cv.drawLine(cx - s * 0.20f, cy - s * 0.12f, cx - s * 0.58f, cy - s * 0.12f, strokeP);
                    cv.drawLine(cx - s * 0.58f, cy - s * 0.12f, cx - s * 0.58f, cy + s * 0.58f, strokeP);
                    cv.drawLine(cx - s * 0.58f, cy + s * 0.58f, cx + s * 0.10f, cy + s * 0.58f, strokeP);
                    break;
                case "vib":
                    cv.save();
                    cv.rotate(-35f, cx, cy);
                    rf.set(cx - s * 0.34f, cy - s * 0.56f, cx + s * 0.34f, cy + s * 0.56f);
                    cv.drawRoundRect(rf, s * 0.16f, s * 0.16f, strokeP);
                    cv.drawLine(cx - s * 0.62f, cy - s * 0.30f, cx - s * 0.62f, cy + s * 0.30f, strokeP);
                    cv.drawLine(cx + s * 0.62f, cy - s * 0.30f, cx + s * 0.62f, cy + s * 0.30f, strokeP);
                    cv.drawLine(cx - s * 0.86f, cy - s * 0.16f, cx - s * 0.86f, cy + s * 0.16f, strokeP);
                    cv.drawLine(cx + s * 0.86f, cy - s * 0.16f, cx + s * 0.86f, cy + s * 0.16f, strokeP);
                    cv.restore();
                    break;
                case "dock_adv":
                    VoimaStyle.drawGear(cv, strokeP, cx, cy, s);
                    break;
                case "dock_app": {
                    float g = s * 0.16f, sz = s * 0.56f;
                    rf.set(cx - g - sz, cy - g - sz, cx - g, cy - g);
                    cv.drawRoundRect(rf, s * 0.16f, s * 0.16f, strokeP);
                    rf.set(cx + g, cy - g - sz, cx + g + sz, cy - g);
                    cv.drawRoundRect(rf, s * 0.16f, s * 0.16f, strokeP);
                    rf.set(cx - g - sz, cy + g, cx - g, cy + g + sz);
                    cv.drawRoundRect(rf, s * 0.16f, s * 0.16f, strokeP);
                    rf.set(cx + g, cy + g, cx + g + sz, cy + g + sz);
                    cv.drawRoundRect(rf, s * 0.16f, s * 0.16f, strokeP);
                    break;
                }
                case "dock_hide":
                    path.reset();
                    path.moveTo(cx - s * 0.62f, cy - s * 0.22f);
                    path.lineTo(cx, cy + s * 0.42f);
                    path.lineTo(cx + s * 0.62f, cy - s * 0.22f);
                    cv.drawPath(path, strokeP);
                    break;
                default:
                    cv.drawCircle(cx, cy, s * 0.45f, strokeP);
                    cv.drawCircle(cx, cy, s * 0.14f, fillP);
                    break;
            }
        }
    }
}
