package dev.thortuner.rs;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.RectF;
import android.view.View;
import java.util.ArrayList;
import java.util.List;

// Native OLED multi-line chart for session CSV detail (FPS, Temp °C, Power W).
final class SessionChartView extends View {
    private final List<Float> fps = new ArrayList<>();
    private final List<Float> temp = new ArrayList<>();
    private final List<Float> watts = new ArrayList<>();
    private final Paint gridP = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint lineP = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint txtP = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Path path = new Path();
    private final RectF rf = new RectF();
    private final float dp;
    private float maxFps = 60f;

    SessionChartView(Context ctx, String csv) {
        super(ctx);
        dp = ctx.getResources().getDisplayMetrics().density;
        gridP.setColor(0xFF22222E);
        gridP.setStrokeWidth(1f * dp);
        gridP.setStyle(Paint.Style.STROKE);

        lineP.setStyle(Paint.Style.STROKE);
        lineP.setStrokeWidth(2.2f * dp);
        lineP.setStrokeCap(Paint.Cap.ROUND);
        lineP.setStrokeJoin(Paint.Join.ROUND);

        txtP.setTextSize(10.5f * dp);
        txtP.setFakeBoldText(true);

        if (csv != null) {
            for (String line : csv.split("\n")) {
                String t = line.trim();
                if (t.isEmpty() || t.startsWith("t,")) continue;
                String[] c = t.split(",");
                if (c.length < 5) continue;
                try {
                    float f = Float.parseFloat(c[1]);
                    float tp = Float.parseFloat(c[3]);
                    float w = Float.parseFloat(c[4]);
                    fps.add(f);
                    temp.add(tp);
                    watts.add(w);
                    if (f > maxFps) maxFps = f;
                } catch (Throwable ignored) { }
            }
        }
        maxFps = Math.max(60f, (float) Math.ceil(maxFps / 15f) * 15f);
    }

    @Override
    protected void onDraw(Canvas cv) {
        float w = getWidth(), h = getHeight();
        float padL = 8 * dp, padR = 8 * dp, padT = 22 * dp, padB = 18 * dp;
        float cw = Math.max(10, w - padL - padR);
        float ch = Math.max(10, h - padT - padB);

        rf.set(padL, padT, w - padR, h - padB);
        for (int i = 0; i <= 3; i++) {
            float y = padT + ch * (i / 3f);
            cv.drawLine(padL, y, w - padR, y, gridP);
        }

        // Legend
        txtP.setColor(0xFF34D399); cv.drawText("FPS (0–" + Math.round(maxFps) + ")", padL, 14 * dp, txtP);
        txtP.setColor(0xFFFF8A33); cv.drawText("Temp (30–90°C)", padL + 105 * dp, 14 * dp, txtP);
        txtP.setColor(0xFF22C7E6); cv.drawText("W (0–18W)", padL + 225 * dp, 14 * dp, txtP);

        if (fps.size() < 2) {
            txtP.setColor(0xFF9696A2);
            cv.drawText(I18n.tr("No CSV samples recorded yet"), padL + 10 * dp, padT + ch * 0.5f, txtP);
            return;
        }

        drawSeries(cv, fps, 0f, maxFps, 0xFF34D399, padL, padT, cw, ch);
        drawSeries(cv, temp, 30f, 90f, 0xFFFF8A33, padL, padT, cw, ch);
        drawSeries(cv, watts, 0f, 18f, 0xFF22C7E6, padL, padT, cw, ch);
    }

    private void drawSeries(Canvas cv, List<Float> vals, float lo, float hi, int col,
                            float x0, float y0, float cw, float ch) {
        int n = vals.size();
        path.reset();
        for (int i = 0; i < n; i++) {
            float x = x0 + cw * (i / (float) (n - 1));
            float norm = ThorCore.LOADED
                    ? ThorCore.normY(vals.get(i), lo, hi)
                    : Math.max(0f, Math.min(1f, (vals.get(i) - lo) / Math.max(0.1f, hi - lo)));
            float y = y0 + ch * (1f - norm);
            if (i == 0) path.moveTo(x, y);
            else path.lineTo(x, y);
        }
        lineP.setColor(col);
        cv.drawPath(path, lineP);
    }
}
