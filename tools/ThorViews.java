import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;
import android.graphics.PixelFormat;
import android.graphics.Rect;
import android.os.Looper;
import android.view.Display;
import android.view.MotionEvent;
import android.view.SurfaceControl;
import android.view.View;
import android.view.WindowManager;
import java.lang.reflect.Array;
import java.lang.reflect.Constructor;
import java.lang.reflect.Method;

// Root helper (app_process / ThorViews <botDisplayId> <x0,y0,x1,y1 normalized 0..1000>)
// Mirrors Display 0 directly onto Display 4 using SurfaceFlinger WindowManager.mirrorDisplay(0)
// with zero CPU copy + touch passthrough back to exact Display 0 coordinates.
// Runs as root so it has READ_FRAME_BUFFER without Magisk/Zygisk.
public class ThorViews {
    private static int topW = 1920, topH = 1080;
    private static int botW = 1240, botH = 1080;
    private static float sx0 = 0f, sy0 = 0f, sx1 = 1f, sy1 = 1f;
    private static float dstX = 0f, dstY = 0f, dstW = 1240f, dstH = 1080f, scale = 1f;
    private static int cropL = 0, cropT = 0;

    private static SurfaceControl mirrorSc;
    private static WindowManager wm;
    private static View hostView;

    private static Method tObtain, tSetDisp, tRecycle, tInject;
    private static Object inputMgr;
    private static Class<?> pcC, ppC;

    public static void main(String[] args) {
        try {
            Looper.prepareMainLooper();
            int botId = args.length >= 1 ? Integer.parseInt(args[0]) : 4;
            String spec = args.length >= 2 ? args[1] : "0,0,1000,1000";
            String[] p = spec.split(";")[0].split(",");
            if (p.length >= 4) {
                sx0 = Math.max(0f, Math.min(0.98f, Float.parseFloat(p[0]) / 1000f));
                sy0 = Math.max(0f, Math.min(0.98f, Float.parseFloat(p[1]) / 1000f));
                sx1 = Math.max(sx0 + 0.02f, Math.min(1f, Float.parseFloat(p[2]) / 1000f));
                sy1 = Math.max(sy0 + 0.02f, Math.min(1f, Float.parseFloat(p[3]) / 1000f));
            }

            Class<?> at = Class.forName("android.app.ActivityThread");
            Object sysMain = at.getMethod("systemMain").invoke(null);
            Context sysCtx = (Context) at.getMethod("getSystemContext").invoke(sysMain);
            Object dm = sysCtx.getSystemService("display");
            Method getDisp = dm.getClass().getMethod("getDisplay", int.class);

            Display topD = (Display) getDisp.invoke(dm, 0);
            Display botD = (Display) getDisp.invoke(dm, botId);
            if (botD == null) {
                System.out.println("error no bottom display " + botId);
                System.exit(1);
            }

            android.graphics.Point pt = new android.graphics.Point();
            if (topD != null) {
                topD.getRealSize(pt);
                if (pt.x > 0 && pt.y > 0) { topW = pt.x; topH = pt.y; }
            }
            botD.getRealSize(pt);
            if (pt.x > 0 && pt.y > 0) { botW = pt.x; botH = pt.y; }

            Context bc = sysCtx.createDisplayContext(botD);
            wm = (WindowManager) bc.getSystemService("window");

            // Compute aspect-preserving crop + scale
            cropL = Math.round(sx0 * topW);
            cropT = Math.round(sy0 * topH);
            int cropR = Math.round(sx1 * topW);
            int cropB = Math.round(sy1 * topH);
            int cw = Math.max(1, cropR - cropL);
            int ch = Math.max(1, cropB - cropT);

            scale = Math.min(botW / (float) cw, botH / (float) ch);
            dstW = cw * scale;
            dstH = ch * scale;
            dstX = (botW - dstW) * 0.5f;
            dstY = (botH - dstH) * 0.5f;

            // Translucent overlay view that catches touches and forwards them to Display 0
            // (no drawText: bare app_process lacks gDefaultTypeface and aborts in libhwui)
            hostView = new View(bc) {
                private final Paint borderP = new Paint(Paint.ANTI_ALIAS_FLAG);
                private final Paint maskP = new Paint();
                {
                    borderP.setStyle(Paint.Style.STROKE);
                    borderP.setColor(0x99FF8A33);
                    borderP.setStrokeWidth(3f);
                    maskP.setStyle(Paint.Style.FILL);
                    maskP.setColor(Color.BLACK);
                }

                @Override
                protected void onDraw(Canvas cv) {
                    cv.drawColor(Color.TRANSPARENT);
                    if (dstY > 0.5f) {
                        cv.drawRect(0f, 0f, botW, dstY, maskP);
                        cv.drawRect(0f, dstY + dstH, botW, botH, maskP);
                    }
                    if (dstX > 0.5f) {
                        cv.drawRect(0f, 0f, dstX, botH, maskP);
                        cv.drawRect(dstX + dstW, 0f, botW, botH, maskP);
                    }
                    cv.drawRect(dstX, dstY, dstX + dstW, dstY + dstH, borderP);
                }
            };
            final long[] lastCornerTap = {0L};
            hostView.setOnTouchListener((v, e) -> {
                if (e.getActionMasked() == MotionEvent.ACTION_DOWN
                        && e.getX() >= botW * 0.80f && e.getY() <= botH * 0.18f) {
                    long now = System.currentTimeMillis();
                    if (now - lastCornerTap[0] <= 380L) {
                        System.out.println("cycle");
                        System.out.flush();
                        lastCornerTap[0] = 0L;
                        return true;
                    }
                    lastCornerTap[0] = now;
                }
                injectTop(e);
                return true;
            });

            WindowManager.LayoutParams lp = new WindowManager.LayoutParams(
                    botW, botH, 2008, // TYPE_SYSTEM_DIALOG (layer 7: above games, strictly below 2038 overlays)
                    8 | 256 | 512 | 0x01000000, // NOT_FOCUSABLE | LAYOUT_IN_SCREEN | NO_LIMITS | HW_ACCEL
                    PixelFormat.TRANSLUCENT);
            lp.gravity = 48 | 3;
            lp.setTitle("ThorViewsRS");
            wm.addView(hostView, lp);

            // Attach SurfaceControl mirror after view gets its SurfaceControl
            final int fCropR = cropR, fCropB = cropB;
            hostView.postDelayed(() -> attachMirror(fCropR, fCropB), 180);

            System.out.println("ready " + botW + "x" + botH + " crop=" + cropL + "," + cropT + "," + cropR + "," + cropB + " scale=" + scale);
            System.out.flush();

            Looper.loop();
        } catch (Throwable t) {
            System.out.println("error " + t);
            System.out.flush();
            System.exit(1);
        }
    }

    private static void attachMirror(int cropR, int cropB) {
        try {
            Object vri = hostView.getClass().getMethod("getViewRootImpl").invoke(hostView);
            if (vri == null) {
                hostView.postDelayed(() -> attachMirror(cropR, cropB), 120);
                return;
            }
            SurfaceControl parentSc = (SurfaceControl) vri.getClass().getMethod("getSurfaceControl").invoke(vri);
            if (parentSc == null || !parentSc.isValid()) {
                hostView.postDelayed(() -> attachMirror(cropR, cropB), 120);
                return;
            }
            Class<?> wmg = Class.forName("android.view.WindowManagerGlobal");
            Object iwm = wmg.getMethod("getWindowManagerService").invoke(null);
            Constructor<SurfaceControl> scCtor = SurfaceControl.class.getDeclaredConstructor();
            scCtor.setAccessible(true);
            SurfaceControl out = scCtor.newInstance();
            boolean ok = (Boolean) iwm.getClass().getMethod("mirrorDisplay", int.class, SurfaceControl.class).invoke(iwm, 0, out);
            if (!ok || !out.isValid()) {
                System.out.println("error mirrorDisplay returned false");
                System.out.flush();
                return;
            }
            mirrorSc = out;
            SurfaceControl.Transaction tx = new SurfaceControl.Transaction();
            tx.reparent(mirrorSc, parentSc);
            tx.setLayer(mirrorSc, -1); // behind translucent border overlay
            tx.setCrop(mirrorSc, new Rect(cropL, cropT, cropR, cropB));
            Class<?> txC = SurfaceControl.Transaction.class;
            txC.getMethod("setMatrix", SurfaceControl.class, float.class, float.class, float.class, float.class)
                    .invoke(tx, mirrorSc, scale, 0f, 0f, scale);
            tx.setPosition(mirrorSc, dstX - cropL * scale, dstY - cropT * scale);
            txC.getMethod("show", SurfaceControl.class).invoke(tx, mirrorSc);
            tx.apply();
            System.out.println("mirror ok");
            System.out.flush();
        } catch (Throwable t) {
            System.out.println("error attach: " + t);
            System.out.flush();
        }
    }

    private static void injectTop(MotionEvent e) {
        try {
            if (tObtain == null) {
                pcC = Class.forName("android.view.MotionEvent$PointerCoords");
                ppC = Class.forName("android.view.MotionEvent$PointerProperties");
                Class<?> me = Class.forName("android.view.MotionEvent");
                tObtain = me.getMethod("obtain", long.class, long.class, int.class, int.class,
                        Array.newInstance(ppC, 0).getClass(), Array.newInstance(pcC, 0).getClass(),
                        int.class, int.class, float.class, float.class, int.class, int.class, int.class, int.class);
                tSetDisp = me.getMethod("setDisplayId", int.class);
                tRecycle = me.getMethod("recycle");
                inputMgr = Class.forName("android.hardware.input.InputManager").getMethod("getInstance").invoke(null);
                tInject = inputMgr.getClass().getMethod("injectInputEvent", Class.forName("android.view.InputEvent"), int.class);
            }
            int n = Math.min(10, e.getPointerCount());
            Object pa = Array.newInstance(pcC, n);
            Object ra = Array.newInstance(ppC, n);
            for (int i = 0; i < n; i++) {
                Object pc = pcC.newInstance();
                Object pp = ppC.newInstance();
                ppC.getField("id").setInt(pp, e.getPointerId(i));
                ppC.getField("toolType").setInt(pp, 1);
                float tx = Math.max(0f, Math.min(topW - 1f, cropL + (e.getX(i) - dstX) / scale));
                float ty = Math.max(0f, Math.min(topH - 1f, cropT + (e.getY(i) - dstY) / scale));
                pcC.getField("x").setFloat(pc, tx);
                pcC.getField("y").setFloat(pc, ty);
                pcC.getField("pressure").setFloat(pc, 1f);
                pcC.getField("size").setFloat(pc, 1f);
                Array.set(pa, i, pc);
                Array.set(ra, i, pp);
            }
            Object ev = tObtain.invoke(null, e.getDownTime(), e.getEventTime(), e.getAction(),
                    n, ra, pa, 0, 0, 1f, 1f, 0, 0, 0x1002, 0);
            tSetDisp.invoke(ev, 0);
            tInject.invoke(inputMgr, ev, 0);
            tRecycle.invoke(ev);
        } catch (Throwable ignored) { }
    }
}
