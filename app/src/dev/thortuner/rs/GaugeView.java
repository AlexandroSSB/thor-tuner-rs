package dev.thortuner.rs;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.LinearGradient;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.RectF;
import android.graphics.Shader;
import android.view.View;

// Hardware-accelerated 120 FPS custom views: 270° ring gauge, zero-alloc ring-buffer sparkline, and LED preview.
public final class GaugeView extends View {
    private final Paint track = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint arc = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint valP = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint lblP = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint subP = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final RectF oval = new RectF();

    private float frac = 0f;
    private String value = "-";
    private final String label;
    private String sub = "";
    private int color = VoimaStyle.ORANGE;

    public GaugeView(Context ctx, String label) {
        super(ctx);
        this.label = label;
        setDefaultFocusHighlightEnabled(false);
        track.setStyle(Paint.Style.STROKE);
        track.setStrokeCap(Paint.Cap.ROUND);
        track.setColor(0xFF1E1E24);

        arc.setStyle(Paint.Style.STROKE);
        arc.setStrokeCap(Paint.Cap.ROUND);
        arc.setColor(color);

        valP.setColor(VoimaStyle.TXT);
        valP.setTextAlign(Paint.Align.CENTER);
        valP.setFakeBoldText(true);

        lblP.setColor(VoimaStyle.MUTED);
        lblP.setTextAlign(Paint.Align.CENTER);

        subP.setColor(0xFF6E6E78);
        subP.setTextAlign(Paint.Align.CENTER);
    }

    public void setData(float f, String v, String s, int c) {
        f = Math.max(0f, Math.min(1f, f));
        if (Math.abs(f - frac) < 0.005f && value.equals(v) && sub.equals(s) && color == c) return;
        frac = f;
        value = v;
        sub = s;
        color = c;
        arc.setColor(c);
        invalidate();
    }

    @Override
    protected void onDraw(Canvas cv) {
        float w = getWidth(), h = getHeight();
        float d = Math.min(w, h * 0.78f);
        if (d <= 4f) return;
        float sw = Math.max(8f, d * 0.085f);
        track.setStrokeWidth(sw);
        arc.setStrokeWidth(sw);
        float cx = w * 0.5f, cy = d * 0.52f;
        float r = d * 0.42f;
        oval.set(cx - r, cy - r, cx + r, cy + r);

        cv.drawArc(oval, 135f, 270f, false, track);
        if (frac > 0.005f) cv.drawArc(oval, 135f, 270f * frac, false, arc);

        float ts = value.length() > 5 ? d * 0.165f : value.length() > 4 ? d * 0.20f : d * 0.24f;
        valP.setTextSize(ts);
        cv.drawText(value, cx, cy + ts * 0.34f, valP);

        lblP.setTextSize(d * 0.135f);
        cv.drawText(label, cx, cy + r + d * 0.17f, lblP);

        if (!sub.isEmpty()) {
            subP.setTextSize(d * 0.115f);
            cv.drawText(sub, cx, cy + r + d * 0.31f, subP);
        }
    }

    public static int heatColor(int t, int g, int o, int r) {
        if (ThorCore.LOADED) return ThorCore.heatColor(t, g, o, r);
        return t <= g ? VoimaStyle.GREEN : (t >= r ? VoimaStyle.RED : VoimaStyle.AMBER);
    }

    // Glowing dual stick LED preview view
    public static final class LedPreviewView extends View {
        private final Paint glow = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint core = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint rim = new Paint(Paint.ANTI_ALIAS_FLAG);
        private int cL = VoimaStyle.ORANGE, cR = VoimaStyle.ORANGE;

        public LedPreviewView(Context ctx) {
            super(ctx);
            setDefaultFocusHighlightEnabled(false);
            rim.setStyle(Paint.Style.STROKE);
            rim.setStrokeWidth(2.5f);
            rim.setColor(VoimaStyle.BORDER);
        }

        public void setLedString(String s) {
            int nl = 0xFF141418, nr = 0xFF141418;
            if (s != null && ThorCore.LOADED) {
                long packed = ThorCore.parseLedPair(s);
                nl = (int) (packed >>> 32);
                nr = (int) (packed & 0xFFFFFFFFL);
            }
            if (nl == cL && nr == cR) return;
            cL = nl;
            cR = nr;
            invalidate();
        }

        @Override
        protected void onDraw(Canvas cv) {
            float h = getHeight(), w = getWidth();
            float r = Math.min(h * 0.34f, w * 0.19f);
            drawDot(cv, w * 0.32f, h * 0.5f, r, cL);
            drawDot(cv, w * 0.72f, h * 0.5f, r, cR);
        }

        private void drawDot(Canvas cv, float cx, float cy, float r, int c) {
            int lum = (Color.red(c) + Color.green(c) + Color.blue(c)) / 3;
            boolean lit = lum > 32;
            if (lit) {
                glow.setColor((c & 0x00FFFFFF) | 0x48000000);
                cv.drawCircle(cx, cy, r * 1.48f, glow);
                glow.setColor((c & 0x00FFFFFF) | 0x22000000);
                cv.drawCircle(cx, cy, r * 1.88f, glow);
            }
            core.setColor(lit ? c : VoimaStyle.CHIP);
            cv.drawCircle(cx, cy, r, core);
            rim.setColor(lit ? ((c & 0x00FFFFFF) | 0xCC000000) : VoimaStyle.BORDER_DIM);
            cv.drawCircle(cx, cy, r, rim);
        }
    }

    // Zero-allocation circular ring-buffer sparkline with cached gradient area fill
    public static final class SparkView extends View {
        private static final int CAP = 60;
        private final float[] pts = new float[CAP];
        private int head = 0;
        private int count = 0;
        private final float lo, hi;
        private final int color;
        private final Paint lineP = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint fillP = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint dotP = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint gridP = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Path path = new Path();
        private final Path fillPath = new Path();
        private float cachedShaderH = -1f;

        public SparkView(Context ctx, float lo, float hi, int color) {
            super(ctx);
            this.lo = lo;
            this.hi = hi;
            this.color = color;
            setDefaultFocusHighlightEnabled(false);
            lineP.setStyle(Paint.Style.STROKE);
            lineP.setStrokeWidth(3.6f);
            lineP.setStrokeCap(Paint.Cap.ROUND);
            lineP.setStrokeJoin(Paint.Join.ROUND);
            lineP.setColor(color);
            dotP.setStyle(Paint.Style.FILL);
            dotP.setColor(color);
            gridP.setColor(VoimaStyle.HAIRLINE);
            gridP.setStrokeWidth(1.5f);
        }

        public void push(float v) {
            if (count < CAP) {
                pts[(head + count) % CAP] = v;
                count++;
            } else {
                pts[head] = v;
                head = (head + 1) % CAP;
            }
            invalidate();
        }

        @Override
        protected void onDraw(Canvas cv) {
            float w = getWidth(), h = getHeight();
            if (w <= 0 || h <= 0) return;
            cv.drawLine(0, h - 2f, w, h - 2f, gridP);
            if (count == 0) return;
            if (cachedShaderH != h) {
                cachedShaderH = h;
                fillP.setShader(new LinearGradient(
                        0, 0, 0, h,
                        (color & 0x00FFFFFF) | 0x42000000,
                        (color & 0x00FFFFFF) | 0x04000000,
                        Shader.TileMode.CLAMP));
            }
            float range = Math.max(1f, hi - lo);
            if (count == 1) {
                float f = Math.max(0f, Math.min(1f, (pts[head] - lo) / range));
                float y = h - 6f - f * (h - 12f);
                fillPath.reset();
                fillPath.moveTo(0, h - 2f);
                fillPath.lineTo(0, y);
                fillPath.lineTo(w - 6f, y);
                fillPath.lineTo(w - 6f, h - 2f);
                fillPath.close();
                cv.drawPath(fillPath, fillP);
                cv.drawLine(0, y, w - 6f, y, lineP);
                cv.drawCircle(w - 6f, y, 4.5f, dotP);
                return;
            }
            path.reset();
            fillPath.reset();
            float lastX = 0f, lastY = h - 6f;
            int span = count - 1;
            for (int i = 0; i < count; i++) {
                float x = (w - 6f) * i / (float) span;
                float val = pts[(head + i) % CAP];
                float f = Math.max(0f, Math.min(1f, (val - lo) / range));
                float y = h - 6f - f * (h - 12f);
                if (i == 0) {
                    path.moveTo(x, y);
                    fillPath.moveTo(x, h - 2f);
                    fillPath.lineTo(x, y);
                } else {
                    path.lineTo(x, y);
                    fillPath.lineTo(x, y);
                }
                lastX = x;
                lastY = y;
            }
            fillPath.lineTo(lastX, h - 2f);
            fillPath.close();
            cv.drawPath(fillPath, fillP);
            cv.drawPath(path, lineP);
            cv.drawCircle(lastX, lastY, 4.5f, dotP);
        }
    }
}
