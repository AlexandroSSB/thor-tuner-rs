import android.os.IBinder;
import java.lang.reflect.Constructor;
import java.lang.reflect.Method;
import java.util.List;

// Atomic single-transaction Android 13 fabricated overlay applier.
// Packs all 65 Material You system_* colors into ONE FabricatedOverlay (com.android.shell:thortuner_theme)
// and commits register + enable + cleanup of legacy oled_* overlays in ONE Binder transaction (~100ms, zero freeze).
public final class ThorTheme {
    private static final String OWNER = "com.android.shell";
    private static final String NAME = "thortuner_theme";
    private static final String[] TONES = {
        "0", "10", "50", "100", "200", "300", "400", "500", "600", "700", "800", "900", "1000"
    };

    public static void main(String[] args) {
        if (args.length < 1) {
            System.err.println("usage: ThorTheme material | apply <spec>");
            System.exit(1);
        }
        try {
            Class<?> sm = Class.forName("android.os.ServiceManager");
            IBinder b = (IBinder) sm.getMethod("getService", String.class).invoke(null, "overlay");
            if (b == null) throw new RuntimeException("overlay service null");
            Class<?> stub = Class.forName("android.content.om.IOverlayManager$Stub");
            Object iom = stub.getMethod("asInterface", IBinder.class).invoke(null, b);

            Class<?> txBuilderCls = Class.forName("android.content.om.OverlayManagerTransaction$Builder");
            Object txB = txBuilderCls.getConstructor().newInstance();
            Class<?> ovIdCls = Class.forName("android.content.om.OverlayIdentifier");
            Class<?> fabCls = Class.forName("android.content.om.FabricatedOverlay");
            Method txUnreg = txBuilderCls.getMethod("unregisterFabricatedOverlay", ovIdCls);
            Method txReg = txBuilderCls.getMethod("registerFabricatedOverlay", fabCls);
            Method txEnable = txBuilderCls.getMethod("setEnabled", ovIdCls, boolean.class, int.class);
            Method txBuild = txBuilderCls.getMethod("build");

            // Clean up any legacy 65-overlay com.android.shell:oled_* entries (and old thortuner_theme on material)
            boolean isMaterial = "material".equals(args[0]);
            Method getInfos = iom.getClass().getMethod("getOverlayInfosForTarget", String.class, int.class);
            @SuppressWarnings("unchecked")
            List<Object> infos = (List<Object>) getInfos.invoke(iom, "android", 0);
            int cleaned = 0;
            boolean alreadyHighest = false;
            if (infos != null) {
                Method mPkg = null, mName = null, mId = null;
                int sz = infos.size();
                for (int idx = 0; idx < sz; idx++) {
                    Object info = infos.get(idx);
                    if (mPkg == null) {
                        Class<?> ic = info.getClass();
                        mPkg = ic.getMethod("getPackageName");
                        mName = ic.getMethod("getOverlayName");
                        mId = ic.getMethod("getOverlayIdentifier");
                    }
                    String pkg = (String) mPkg.invoke(info);
                    String oname = (String) mName.invoke(info);
                    if (OWNER.equals(pkg) && NAME.equals(oname) && idx == sz - 1) {
                        alreadyHighest = true;
                    }
                    if (OWNER.equals(pkg) && oname != null
                            && (oname.startsWith("oled_") || (NAME.equals(oname) && (isMaterial || !alreadyHighest)))) {
                        Object id = mId.invoke(info);
                        txEnable.invoke(txB, id, false, 0);
                        txUnreg.invoke(txB, id);
                        cleaned++;
                    }
                }
            }

            Object newId = null;
            if (!isMaterial) {
                if (args.length < 2) throw new IllegalArgumentException("missing palette spec");
                Class<?> fabBuilderCls = Class.forName("android.content.om.FabricatedOverlay$Builder");
                Constructor<?> fbCtor = fabBuilderCls.getConstructor(String.class, String.class, String.class);
                Object fb = fbCtor.newInstance(OWNER, NAME, "android");
                Method setRes = fabBuilderCls.getMethod("setResourceValue", String.class, int.class, int.class);

                String[] groups = args[1].split(";");
                int added = 0;
                for (String gSpec : groups) {
                    int colon = gSpec.indexOf(':');
                    if (colon <= 0) continue;
                    String group = gSpec.substring(0, colon);
                    String[] hexes = gSpec.substring(colon + 1).split(",");
                    for (int i = 0; i < TONES.length && i < hexes.length; i++) {
                        int argb = (int) Long.parseLong(hexes[i].trim(), 16);
                        setRes.invoke(fb, "android:color/system_" + group + "_" + TONES[i], 0x1c, argb);
                        added++;
                    }
                }
                if (added == 0) throw new IllegalArgumentException("empty palette");
                Object fab = fabBuilderCls.getMethod("build").invoke(fb);
                newId = fabCls.getMethod("getIdentifier").invoke(fab);
                txReg.invoke(txB, fab);
                txEnable.invoke(txB, newId, true, 0);
            }

            Object tx = txBuild.invoke(txB);
            Class<?> txCls = Class.forName("android.content.om.OverlayManagerTransaction");
            iom.getClass().getMethod("commit", txCls).invoke(iom, tx);
            System.out.println("OK cleaned=" + cleaned);
        } catch (Throwable t) {
            t.printStackTrace(System.err);
            System.exit(2);
        }
    }
}
