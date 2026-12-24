package com.skinplay;

import android.app.AlertDialog;
import android.content.Context;
import android.content.SharedPreferences;
import android.graphics.Canvas;
import android.graphics.LinearGradient;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.Shader;
import android.graphics.Typeface;
import android.os.Handler;
import android.os.HandlerThread;
import android.os.SystemClock;
import android.text.InputType;
import android.view.GestureDetector;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import android.widget.AdapterView;
import android.widget.ArrayAdapter;
import android.widget.Button;
import android.widget.CheckBox;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.SeekBar;
import android.widget.Spinner;
import android.widget.TextView;
import android.widget.Toast;

import androidx.media3.common.Player;

import java.util.ArrayList;
import java.util.List;
import java.util.Locale;

import static com.skinplay.SevenPhases.*;

/**
 * Ventana del "Spectrum Analyzer" de Seven Phases (modo oculto: mantener presionado el visualizador).
 * El dibujo sigue a Display::drawBackground/drawForeground (src/sa.display.h) en un espacio del tamaño
 * del plugin (653 px de ancho) que luego se escala a la pantalla.
 *
 * Gestos: arrastrar = frecuencia y nivel bajo el dedo (como el puntero del original); doble toque =
 * reiniciar (como el doble clic); mantener presionado = opciones y presets (como el clic derecho).
 */
public class AnalyzerView extends View {

    private static final int LW = 653;              // ancho lógico (config::displaySize)
    private static final int BAR_PAD = 2;
    private static final int GP_X = 24, GP_Y = 16, GP_W = 24, GP_H = 16; // config::gridPad
    private static final double[][] FREQ_DEC = {
            {25, 1}, {40, 0}, {50, 1}, {60, 0}, {70, 0}, {80, 0}, {90, 0}, {100, 1}, {200, 1}, {300, 0},
            {400, 0}, {500, 1}, {600, 0}, {700, 0}, {800, 0}, {900, 0}, {1000, 1}, {2000, 1}, {3000, 0},
            {4000, 0}, {5000, 1}, {6000, 0}, {7000, 0}, {8000, 0}, {9000, 0}, {10000, 1}, {20000, 1}};
    private static final double[][] FREQ_OCT = {
            {31.25, 1}, {62.5, 1}, {125, 1}, {250, 1}, {500, 1}, {1000, 1}, {2000, 1}, {4000, 1},
            {8000, 1}, {16000, 1}};

    /** El preset que el usuario armó en Logic (captura de Settings v1.09). */
    static final String LOGIC_NAME = "Logic";
    static final int[] LOGIC = {2, 1, 15, 0, 3000, 1, 3, 0, 0, 2000, 3, 1, 2, 5, 51, 5, 1, 0, 0};

    private final SkinView main;
    private final int[] s;                 // ajustes (los 27 del original)
    private final SevenPhases an = new SevenPhases();
    private final SevenPhases.Display disp = new SevenPhases.Display();
    private Player player;

    // hilo del motor: cada 48 ms pasa el audio oído desde la última vez y hace Display::poll
    private HandlerThread thread;
    private Handler worker;
    private volatile boolean playing, running, rebuild = true, resetReq;
    private int engineRate;
    private long fed = -1;
    private double silenceAcc;
    private final float[] bl = new float[4096], br = new float[4096];

    // copia para dibujar
    private final double[] peakDb = new double[MAX_BANDS], holdDb = new double[MAX_BANDS], avrgDb = new double[MAX_BANDS];
    private int nBands;
    private double freqMin = 20, freqMax = 20000;
    private boolean frozen;

    // puntero
    private float ptrX = -1, ptrY = -1;
    private long ptrUntil;

    private final Paint fill = new Paint(), line = new Paint(Paint.ANTI_ALIAS_FLAG), text = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Path path = new Path();
    private float k = 1; // px de pantalla por px lógico
    private final GestureDetector gestures;

    public AnalyzerView(Context c, SkinView main) {
        super(c);
        this.main = main;
        s = load(c);
        text.setTypeface(Typeface.create("sans-serif", Typeface.NORMAL));
        text.setTextSize(9); // Tahoma -9
        line.setStyle(Paint.Style.STROKE);
        line.setStrokeCap(Paint.Cap.BUTT);
        line.setStrokeJoin(Paint.Join.ROUND);
        gestures = new GestureDetector(c, new GestureDetector.SimpleOnGestureListener() {
            @Override
            public boolean onDown(MotionEvent e) {
                pointer(e);
                return true;
            }

            @Override
            public boolean onDoubleTap(MotionEvent e) {
                resetReq = true;
                performHapticFeedback(android.view.HapticFeedbackConstants.CONFIRM);
                return true;
            }

            @Override
            public void onLongPress(MotionEvent e) {
                performHapticFeedback(android.view.HapticFeedbackConstants.LONG_PRESS);
                ptrUntil = 0;
                openOptions();
            }
        });
    }

    public void setPlayer(Player p) {
        player = p;
    }

    // ------------------------------------------------------------------ ajustes guardados

    private static int[] load(Context c) {
        SharedPreferences p = Library.prefs(c);
        int[] v = SevenPhases.defaults();
        if (!p.contains("sa_0")) System.arraycopy(LOGIC, 0, v, 0, SETTINGS_IN_PRESET); // de entrada, el de Logic
        for (int i = 0; i < COUNT; i++) v[i] = clamp(i, p.getInt("sa_" + i, v[i]));
        return v;
    }

    private void save() {
        SharedPreferences.Editor e = Library.prefs(getContext()).edit();
        for (int i = 0; i < COUNT; i++) e.putInt("sa_" + i, s[i]);
        e.apply();
    }

    private void set(int i, int v) {
        v = clamp(i, v);
        if (s[i] == v) return;
        s[i] = v;
        if (i == BANDS_PER_OCTAVE) rebuild = true;
        save();
        invalidate();
    }

    // ------------------------------------------------------------------ ciclo

    @Override
    protected void onMeasure(int wSpec, int hSpec) {
        int w = MeasureSpec.getSize(wSpec);
        float sc = main.pixelScale();
        if (sc <= 0 || main.getWidth() == 0) sc = w / (float) SkinView.W;
        setMeasuredDimension(w, Math.round(SkinView.H * sc));
    }

    @Override
    protected void onVisibilityChanged(View changed, int visibility) {
        super.onVisibilityChanged(changed, visibility);
        update();
    }

    @Override
    protected void onAttachedToWindow() {
        super.onAttachedToWindow();
        update();
    }

    @Override
    protected void onDetachedFromWindow() {
        stopEngine();
        super.onDetachedFromWindow();
    }

    @Override
    protected void onWindowVisibilityChanged(int v) {
        super.onWindowVisibilityChanged(v);
        update();
    }

    @Override
    public void onWindowFocusChanged(boolean f) {
        super.onWindowFocusChanged(f);
        update();
    }

    /** Arranca o detiene el motor según si la ventana se ve. */
    public void update() {
        boolean want = isAttachedToWindow() && isShown() && getWindowVisibility() == VISIBLE;
        if (want) startEngine();
        else stopEngine();
    }

    private void startEngine() {
        if (running) return;
        running = true;
        AnaTap.INSTANCE.enabled = true;
        fed = -1;
        thread = new HandlerThread("analizador", android.os.Process.THREAD_PRIORITY_DISPLAY);
        thread.start();
        worker = new Handler(thread.getLooper());
        worker.post(poll);
        post(uiTick);
    }

    public void stopEngine() {
        if (!running) return;
        running = false;
        AnaTap.INSTANCE.enabled = false;
        removeCallbacks(uiTick);
        if (thread != null) thread.quitSafely();
        thread = null;
        worker = null;
    }

    private final Runnable uiTick = new Runnable() {
        @Override
        public void run() {
            Player p = player;
            playing = p != null && p.isPlaying();
            if (running) postDelayed(this, 100);
        }
    };

    private final Runnable poll = new Runnable() {
        long next;

        @Override
        public void run() {
            if (!running) return;
            long now = SystemClock.uptimeMillis();
            if (next == 0 || now - next > 500) next = now;
            next += POLL_TIME;
            step();
            Handler h = worker;
            if (h != null && running) h.postAtTime(this, next);
        }
    };

    /** Lo que en el plugin hacen process() (con el audio oído desde el último poll) y Display::poll. */
    private void step() {
        AnaTap tap = AnaTap.INSTANCE;
        int rate = tap.sampleRate();
        if (rebuild || rate != engineRate) {
            rebuild = false;
            engineRate = rate;
            an.update(rate, BPO[s[BANDS_PER_OCTAVE]]);
            synchronized (disp) {
                disp.settingsChanged(an);
            }
            fed = -1;
        }
        if (resetReq) {
            resetReq = false;
            synchronized (disp) {
                disp.reset();
            }
        }
        int ch = s[INPUT_CHANNEL];
        long end = tap.heardEnd();
        if (playing && end > 0) {
            if (fed < 0 || end < fed || end - fed > AnaTap.SIZE / 2) fed = Math.max(0, end - rate * POLL_TIME / 1000);
            while (fed < end) {
                int n = (int) Math.min(bl.length, end - fed);
                if (!tap.copy(fed, n, bl, br)) {
                    fed = end;
                    break;
                }
                an.process(bl, br, 0, n, ch);
                fed += n;
            }
            silenceAcc = 0;
        } else {
            // en pausa el "anfitrión" sigue mandando silencio y los medidores caen, como en una DAW
            fed = -1;
            silenceAcc += rate * (POLL_TIME / 1000.0);
            int n = (int) silenceAcc;
            silenceAcc -= n;
            java.util.Arrays.fill(bl, 0);
            while (n > 0) {
                int m = Math.min(n, bl.length);
                an.process(bl, bl, 0, m, ch);
                n -= m;
            }
        }
        synchronized (disp) {
            disp.poll(an, s);
            if (!frozen) {
                nBands = disp.nBands;
                freqMin = disp.freqMin;
                freqMax = disp.freqMax;
                for (int i = 0; i < nBands; i++) {
                    peakDb[i] = disp.peak[i].peak;
                    holdDb[i] = disp.peak[i].hold;
                    avrgDb[i] = disp.avrg[i];
                }
            }
        }
        postInvalidateOnAnimation();
    }

    // ------------------------------------------------------------------ dibujo

    // rectángulo de la rejilla y escalas (Display::gridRect, barWidth, gridLevelScale)
    private int gx, gy, gw, gh, barWidth = 1;
    private double levelScale = 1;

    private static int opaque(int c) {
        return 0xFF000000 | c;
    }

    @Override
    protected void onDraw(Canvas c) {
        int vw = getWidth(), vh = getHeight();
        if (vw == 0) return;
        k = vw / (float) LW;
        int lh = Math.round(vh / k);
        c.save();
        c.scale(k, k);
        int n;
        double[] pk = new double[MAX_BANDS], hd = new double[MAX_BANDS], av = new double[MAX_BANDS];
        double fmin, fmax;
        synchronized (disp) {
            n = nBands;
            fmin = freqMin;
            fmax = freqMax;
            System.arraycopy(peakDb, 0, pk, 0, n);
            System.arraycopy(holdDb, 0, hd, 0, n);
            System.arraycopy(avrgDb, 0, av, 0, n);
        }
        if (n <= 0) n = 1;
        drawBackground(c, LW, lh, n, fmin, fmax);
        drawForeground(c, n, pk, hd, av, fmin, fmax);
        c.restore();
    }

    private void drawBackground(Canvas c, int w0, int h0, int n, double fmin, double fmax) {
        // fondo: degradado diagonal A (arriba izq.) → B (abajo der.)
        int ca = opaque(s[BKG_TOP_COLOR]), cb = opaque(s[BKG_BOTTOM_COLOR]);
        float t = (float) (2 / (1.0 / (w0 * (double) w0) + 1.0 / (h0 * (double) h0)));
        fill.setShader(new LinearGradient(0, 0, t / w0, t / h0, ca, cb, Shader.TileMode.CLAMP));
        c.drawRect(0, 0, w0, h0, fill);
        fill.setShader(null);

        int width = w0 - GP_X - GP_W;
        barWidth = (width - BAR_PAD - 1) / n - BAR_PAD;
        if (barWidth < 1) barWidth = 1;
        width = 1 + BAR_PAD + n * (barWidth + BAR_PAD);
        gx = (w0 - width) / 2;
        gw = width;
        gy = GP_Y;
        gh = h0 - GP_Y - GP_H;
        levelScale = (gh - BAR_PAD * 2 - 2) / (double) s[LEVEL_RANGE];

        c.save();
        c.translate(gx, gy);
        line.setStrokeWidth(1);
        line.setColor(s[GRID_BORDER_COLOR]);
        c.drawRect(0, 0, gw, gh, line);

        // líneas verticales y frecuencias
        double r1 = 1. / fmin, r2 = 1. / Math.log(r1 * fmax);
        int x = BAR_PAD + barWidth / 2;
        int w = gw - x * 2 - 2;
        double[][] g = s[FREQ_GRID_TYPE] == 0 ? FREQ_DEC : FREQ_OCT;
        for (double[] f : g) {
            int xx = 1 + x + (int) (w * r2 * Math.log(f[0] * r1) + .5);
            line.setColor(s[GRID_LINE_COLOR]);
            c.drawLine(xx + .5f, 1, xx + .5f, gh, line);
            if (f[1] > 0) {
                String l = freqString(f[0]);
                text.setColor(s[GRID_LABEL_COLOR]);
                c.drawText(l, xx + 2 - 3 * l.length(), gh + 11, text);
            }
        }

        // líneas horizontales y dB
        int top = s[LEVEL_CEIL], grid = s[LEVEL_GRID], range = s[LEVEL_RANGE];
        int level = top - top % grid;
        if (level > top) level -= grid;
        while (level > (top - range)) {
            int y = BAR_PAD + 1 + (int) (levelScale * (top - level));
            if (level < top) {
                line.setColor(s[GRID_LINE_COLOR]);
                c.drawLine(1, y + .5f, gw, y + .5f, line);
            }
            String l = (level >= 0 ? " " : "") + level;
            text.setColor(s[GRID_LABEL_COLOR]);
            c.drawText(l, -5 * l.length(), y + 2 + 3, text);
            c.drawText(l, gw + 4, y + 2 + 3, text);
            level -= grid;
        }
        c.restore();
    }

    private void drawForeground(Canvas c, int n, double[] pk, double[] hd, double[] av, double fmin, double fmax) {
        int x = gx + BAR_PAD + 1;
        int y = gy + BAR_PAD + 1;
        int h = gh - BAR_PAD * 2 - 1;
        int w = gw - BAR_PAD * 2 - 1;
        c.save();
        c.clipRect(x - 1, y, x - 1 + w, y + h);
        c.translate(0, y);

        // x de las barras
        float[] bx0 = new float[n], bx1 = new float[n];
        int bw = Math.max(barWidth, (barWidth + BAR_PAD + 1) >> 1);
        int v = barWidth + BAR_PAD - bw;
        for (int i = 0; i < n; i++) {
            bx0[i] = x;
            x += bw;
            bx1[i] = x;
            x += v;
        }
        // x de la curva (con un punto extra a cada lado)
        float[] px = new float[n + 2], py = new float[n + 2];
        float xx = gx + BAR_PAD + (bw + 1) * .5f;
        int step = barWidth + BAR_PAD;
        for (int i = 0; i < n; i++) {
            px[i + 1] = xx;
            xx += step;
        }
        px[0] = px[1] - (step + BAR_PAD);
        px[n + 1] = px[n] + (step + BAR_PAD);

        int holdType = s[HOLD_BAR_TYPE], avrgType = s[AVRG_BAR_TYPE];
        if (holdType != 2 && s[PEAK_ENABLE] != 0) drawBars(c, false, PEAK_COLOR, h, n, bx0, bx1, pk);
        if (s[HOLD_ENABLE] != 0) {
            if (holdType != 0) drawCurve(c, HOLD_COLOR, HOLD_BAR_SIZE, px, py, n, hd, holdType == 2);
            else drawBars(c, true, HOLD_COLOR, s[HOLD_BAR_SIZE], n, bx0, bx1, hd);
        }
        if (holdType == 2 && s[PEAK_ENABLE] != 0) drawBars(c, false, PEAK_COLOR, h, n, bx0, bx1, pk);
        if (s[AVRG_ENABLE] != 0) {
            if (avrgType != 0) drawCurve(c, AVRG_COLOR, AVRG_BAR_SIZE, px, py, n, av, avrgType == 2);
            else drawBars(c, true, AVRG_COLOR, s[AVRG_BAR_SIZE], n, bx0, bx1, av);
        }
        c.restore();
        drawPointerInfo(c, fmin, fmax, y);
        if (frozen) {
            text.setColor(s[GRID_LABEL_COLOR]);
            c.drawText("CONGELADO", gx + 4, gy - 4, text);
        }
    }

    private void drawBars(Canvas c, boolean thin, int color, int h, int n, float[] x0, float[] x1, double[] level) {
        fill.setColor(s[color]);
        int ceil = s[LEVEL_CEIL];
        for (int i = 0; i < n; i++) {
            int y = (int) (levelScale * (ceil - level[i]));
            int bottom = thin ? y + h : h;
            c.drawRect(x0[i] - .5f, y - .5f, x1[i] - .5f, bottom - .5f, fill);
        }
    }

    private void drawCurve(Canvas c, int colorIdx, int widthIdx, float[] px, float[] py, int n, double[] level, boolean doFill) {
        double ceil = s[LEVEL_CEIL] * levelScale;
        for (int i = 0; i < n; i++) py[i + 1] = (float) (ceil - level[i] * levelScale);
        if (n >= 2) {
            py[0] = py[1] * 2 - py[2];
            if (py[n - 1] < py[n]) py[n + 1] = py[n] * 2 - py[n - 1];
            else py[n + 1] = py[n];
        } else {
            py[0] = py[n + 1] = py[1];
        }
        int count = n + 2;
        float[][] sp = spline(px, py, count);
        int color = s[colorIdx];
        float width = .667f * (.5f + s[widthIdx]);
        path.reset();
        path.moveTo(sp[0][0] - .5f, sp[1][0] - .5f);
        for (int i = 1; i < sp[0].length; i++) path.lineTo(sp[0][i] - .5f, sp[1][i] - .5f);
        if (doFill) {
            // máscara: la curva (subida media línea) cerrada por las esquinas de abajo de la rejilla
            int fc = (color & 0xffffff) + ((color >>> 1) & 0xff000000);
            Path f = new Path();
            float up = -.5f * width;
            f.moveTo(sp[0][0] - .5f, sp[1][0] - .5f + up);
            for (int i = 1; i < sp[0].length; i++) f.lineTo(sp[0][i] - .5f, sp[1][i] - .5f + up);
            f.lineTo(gx + gw - .5f, -1 + gh - .5f + up);
            f.lineTo(gx - .5f, -1 + gh - .5f + up);
            f.close();
            f.setFillType(Path.FillType.EVEN_ODD);
            fill.setColor(fc);
            c.drawPath(f, fill);
            color = fc;
        }
        line.setColor(color);
        line.setStrokeWidth(width);
        c.drawPath(path, line);
    }

    /** sp::CardinalSpline&lt;16, 50&gt; (curves.h): 16 tramos por segmento, tensión 50 %. */
    private static final int SEG = 16;
    private static final float[][] SK = new float[SEG][4];

    static {
        float t = .5f;
        for (int i = 0; i < SEG; i++) {
            float s1 = i * (1f / SEG), s2 = s1 * s1, s3 = s2 * s1;
            SK[i][0] = -s3 * t + 2 * (s2 * t) - s1 * t;
            SK[i][1] = s3 * (2 - t) - s2 * (3 - t) + 1;
            SK[i][2] = -s3 * (2 - t) + s2 * (3 - 2 * t) + s1 * t;
            SK[i][3] = s3 * t - s2 * t;
        }
    }

    static float[][] spline(float[] x, float[] y, int n) {
        int out = (n - 1) * SEG + 1;
        float[] ox = new float[out], oy = new float[out];
        // ventana {anterior, desde, hasta, siguiente}; el primero y el último se repiten
        int o = 0;
        for (int seg = 0; seg < n - 1; seg++) {
            int a = Math.max(0, seg - 1), b = seg, cc = seg + 1, d = Math.min(n - 1, seg + 2);
            for (int i = 0; i < SEG; i++) {
                float[] kk = SK[i];
                ox[o] = x[a] * kk[0] + x[b] * kk[1] + x[cc] * kk[2] + x[d] * kk[3];
                oy[o] = y[a] * kk[0] + y[b] * kk[1] + y[cc] * kk[2] + y[d] * kk[3];
                o++;
            }
        }
        ox[o] = x[n - 1];
        oy[o] = y[n - 1];
        return new float[][]{ox, oy};
    }

    private void drawPointerInfo(Canvas c, double fmin, double fmax, int fy) {
        if (ptrX < 0 || SystemClock.uptimeMillis() > ptrUntil) return;
        float mx0 = ptrX / k, my0 = ptrY / k;
        if (mx0 < gx || mx0 >= gx + gw || my0 < gy || my0 >= gy + gh) return;
        int right = gx + gw;
        int bar = BAR_PAD + barWidth / 2;
        c.save();
        c.translate(0, fy);
        fill.setColor(s[GRID_LABEL_COLOR]);
        c.drawRect(right - 85, -1, right - BAR_PAD, 18 - BAR_PAD, fill);
        int ca = opaque(s[BKG_TOP_COLOR]), cb = opaque(s[BKG_BOTTOM_COLOR]);
        int cc = ((ca & 0xFEFEFEFE) >>> 1) + ((cb & 0xFEFEFEFE) >>> 1);
        double mx = mx0 - gx - bar;
        int gxw = gw - bar * 2 - 2;
        double freq = fmin * Math.exp(Math.log(fmax / fmin) * mx / gxw);
        double level = s[LEVEL_CEIL] - (my0 - gy - 1) / levelScale;
        if (level > 0) level += 1 / levelScale;
        String t = String.format(Locale.ROOT, "%dHz, %.1fdB", (int) (freq + .51), .5 * (int) (2. * level));
        text.setColor(cc);
        float tw = text.measureText(t);
        c.drawText(t, right - BAR_PAD - 3 - tw, 11, text);
        // marca vertical donde está el dedo
        line.setStrokeWidth(1);
        line.setColor(s[GRID_LABEL_COLOR]);
        c.restore();
        c.drawLine(mx0, gy + 1, mx0, gy + gh, line);
        postInvalidateDelayed(200);
    }

    static String freqString(double v) {
        if (v < 1000) return String.format(Locale.ROOT, "%.0f", v);
        int rem = (int) (.01 * (v % 1000));
        return rem != 0 ? ((int) (.001 * v)) + "k" + rem : ((int) (.001 * v)) + "k";
    }

    // ------------------------------------------------------------------ toque

    private void pointer(MotionEvent e) {
        ptrX = e.getX();
        ptrY = e.getY();
        ptrUntil = SystemClock.uptimeMillis() + 2500;
        invalidate();
    }

    @Override
    public boolean onTouchEvent(MotionEvent e) {
        getParent().requestDisallowInterceptTouchEvent(true);
        gestures.onTouchEvent(e);
        if (e.getActionMasked() == MotionEvent.ACTION_MOVE) pointer(e);
        return true;
    }

    // ------------------------------------------------------------------ opciones (sa.editor.h)

    private static final String[] LABEL = {"Channel", "On", "Decay (dB/s)", "On", "Time (s)", "Show As", "Size (px)",
            "On", "Infinite", "Time (s)", "Decay (dB/s)", "Show As", "Size (px)", "Ceiling (dB)", "Range (dB)",
            "Grid (dB)", "Freq. Grid", "Bands/Octave", "Slope (dB/oct)",
            "Peak", "Peak Hold", "Average", "Grid Border", "Grid Line", "Grid Label", "Background A", "Background B"};
    private static final String[][] ENUMS = new String[COUNT][];

    static {
        ENUMS[INPUT_CHANNEL] = new String[]{"Left", "Right", "Both", "Mix"};
        ENUMS[AVRG_BAR_TYPE] = ENUMS[HOLD_BAR_TYPE] = new String[]{"Bars", "Curve", "Curve Fill"};
        ENUMS[FREQ_GRID_TYPE] = new String[]{"Decade", "Octave"};
        ENUMS[BANDS_PER_OCTAVE] = new String[]{"3", "4", "6"};
    }

    private static String valueText(int i, int v) {
        if (i == AVRG_TIME || i == HOLD_TIME) return String.format(Locale.ROOT, "%.1f", v / 1000.0);
        if (i == AVRG_SLOPE) return String.format(Locale.ROOT, "%.1f", .5 * v);
        return String.valueOf(v);
    }

    private final List<Runnable> refreshers = new ArrayList<>();
    private boolean refreshing;

    private void openOptions() {
        Context ctx = getContext();
        float dp = getResources().getDisplayMetrics().density;
        refreshers.clear();
        LinearLayout col = new LinearLayout(ctx);
        col.setOrientation(LinearLayout.VERTICAL);
        int pad = Math.round(16 * dp);
        col.setPadding(pad, Math.round(8 * dp), pad, pad);

        // presets
        col.addView(header(ctx, "Presets"));
        Spinner presets = new Spinner(ctx);
        List<String> names = new ArrayList<>();
        List<int[]> values = new ArrayList<>();
        List<Boolean> mine = new ArrayList<>();
        names.add(". . .");
        values.add(null);
        mine.add(false);
        names.add("Default");
        values.add(SevenPhases.defaults());
        mine.add(false);
        for (int i = 0; i < PRESETS.length; i++) {
            names.add(PRESET_NAMES[i]);
            values.add(PRESETS[i]);
            mine.add(false);
        }
        names.add(LOGIC_NAME);
        values.add(LOGIC);
        mine.add(false);
        for (String[] up : userPresets()) {
            names.add(up[0]);
            values.add(parse(up[1]));
            mine.add(true);
        }
        presets.setAdapter(new ArrayAdapter<>(ctx, android.R.layout.simple_spinner_dropdown_item, names));
        presets.setOnItemSelectedListener(new AdapterView.OnItemSelectedListener() {
            @Override
            public void onItemSelected(AdapterView<?> parent, View view, int pos, long id) {
                int[] v = values.get(pos);
                if (v == null) return;
                // "Keep current colors when loading presets" (activado por defecto en el original)
                for (int i = 0; i < SETTINGS_IN_PRESET; i++) set(i, v[i]);
                refreshAll();
            }

            @Override
            public void onNothingSelected(AdapterView<?> parent) {
            }
        });
        col.addView(presets);
        LinearLayout pb = new LinearLayout(ctx);
        Button saveB = new Button(ctx);
        saveB.setText(Tr.s("Guardar preset…", "Save preset…"));
        saveB.setOnClickListener(b -> savePresetDialog());
        Button delB = new Button(ctx);
        delB.setText(Tr.s("Borrar", "Delete"));
        delB.setOnClickListener(b -> {
            int pos = presets.getSelectedItemPosition();
            if (pos < 0 || !mine.get(pos)) {
                Toast.makeText(ctx, Tr.s("Elige primero un preset tuyo", "Pick one of your own presets first"), Toast.LENGTH_SHORT).show();
                return;
            }
            deleteUserPreset(names.get(pos));
            Toast.makeText(ctx, Tr.s("Borrado: ", "Deleted: ") + names.get(pos), Toast.LENGTH_SHORT).show();
        });
        pb.addView(saveB);
        pb.addView(delB);
        col.addView(pb);

        col.addView(header(ctx, "Settings"));
        col.addView(row(ctx, INPUT_CHANNEL));
        col.addView(sub(ctx, "Peak"));
        for (int i : new int[]{PEAK_ENABLE, PEAK_DECAY}) col.addView(row(ctx, i));
        col.addView(sub(ctx, "Peak Hold"));
        for (int i : new int[]{HOLD_ENABLE, HOLD_INFINITE, HOLD_TIME, HOLD_DECAY, HOLD_BAR_TYPE, HOLD_BAR_SIZE})
            col.addView(row(ctx, i));
        col.addView(sub(ctx, "Average"));
        for (int i : new int[]{AVRG_ENABLE, AVRG_TIME, AVRG_SLOPE, AVRG_BAR_TYPE, AVRG_BAR_SIZE})
            col.addView(row(ctx, i));
        col.addView(sub(ctx, "Level / Frequency"));
        for (int i : new int[]{LEVEL_CEIL, LEVEL_RANGE, LEVEL_GRID, FREQ_GRID_TYPE, BANDS_PER_OCTAVE})
            col.addView(row(ctx, i));

        col.addView(header(ctx, "Colors (AARRGGBB)"));
        for (int i = COLORS_INDEX; i < COUNT; i++) col.addView(colorRow(ctx, i));
        Button defColors = new Button(ctx);
        defColors.setText(Tr.s("Colores por defecto", "Default colors"));
        defColors.setOnClickListener(b -> {
            for (int i = COLORS_INDEX; i < COUNT; i++) set(i, DESC[i][3]);
            refreshAll();
        });
        col.addView(defColors);

        TextView about = new TextView(ctx);
        about.setText(Tr.s("Seven Phases Spectrum Analyzer 1.09 · Copyright (c) 2008-2015 Max Mikhailov · Licencia MIT\n", "Seven Phases Spectrum Analyzer 1.09 · Copyright (c) 2008-2015 Max Mikhailov · MIT License\n")
                + Tr.s("Doble toque: reiniciar picos y promedios. Arrastrar: frecuencia y nivel.", "Double tap: reset peaks and averages. Drag: frequency and level."));
        about.setTextSize(11);
        about.setAlpha(.7f);
        about.setPadding(0, pad, 0, 0);
        col.addView(about);

        ScrollView sv = new ScrollView(ctx);
        sv.addView(col);
        new AlertDialog.Builder(ctx, android.R.style.Theme_DeviceDefault_Dialog_Alert)
                .setTitle("Spectrum Analyzer")
                .setView(sv)
                .setPositiveButton(Tr.s("Cerrar", "Close"), null)
                .setNeutralButton(frozen ? Tr.s("Descongelar", "Unfreeze") : Tr.s("Congelar", "Freeze"), (d, w) -> {
                    frozen = !frozen;
                    invalidate();
                })
                .setNegativeButton(Tr.s("Reiniciar", "Reset"), (d, w) -> resetReq = true)
                .show();
    }

    private void refreshAll() {
        refreshing = true;
        for (Runnable r : refreshers) r.run();
        refreshing = false;
    }

    private static TextView header(Context ctx, String t) {
        TextView v = new TextView(ctx);
        v.setText(t);
        v.setTextSize(16);
        v.setTypeface(Typeface.DEFAULT_BOLD);
        v.setPadding(0, 24, 0, 6);
        return v;
    }

    private static TextView sub(Context ctx, String t) {
        TextView v = new TextView(ctx);
        v.setText(t);
        v.setTextSize(13);
        v.setTypeface(Typeface.DEFAULT_BOLD);
        v.setAlpha(.8f);
        v.setPadding(0, 14, 0, 2);
        return v;
    }

    private View row(Context ctx, int i) {
        LinearLayout r = new LinearLayout(ctx);
        r.setOrientation(LinearLayout.HORIZONTAL);
        r.setGravity(android.view.Gravity.CENTER_VERTICAL);
        int[] d = DESC[i];
        if (d[0] == 0 && d[1] == 1 && ENUMS[i] == null) {
            CheckBox cb = new CheckBox(ctx);
            cb.setText(LABEL[i]);
            cb.setChecked(s[i] != 0);
            cb.setOnCheckedChangeListener((b, on) -> {
                if (!refreshing) set(i, on ? 1 : 0);
            });
            refreshers.add(() -> cb.setChecked(s[i] != 0));
            r.addView(cb);
            return r;
        }
        TextView l = new TextView(ctx);
        l.setText(LABEL[i] + ":");
        l.setMinWidth((int) (110 * getResources().getDisplayMetrics().density));
        r.addView(l);
        if (ENUMS[i] != null) {
            Spinner sp = new Spinner(ctx);
            sp.setAdapter(new ArrayAdapter<>(ctx, android.R.layout.simple_spinner_dropdown_item, ENUMS[i]));
            sp.setSelection(s[i] - d[0]);
            sp.setOnItemSelectedListener(new AdapterView.OnItemSelectedListener() {
                @Override
                public void onItemSelected(AdapterView<?> parent, View view, int pos, long id) {
                    if (!refreshing) set(i, pos + d[0]);
                }

                @Override
                public void onNothingSelected(AdapterView<?> parent) {
                }
            });
            refreshers.add(() -> sp.setSelection(s[i] - d[0]));
            r.addView(sp, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1));
            return r;
        }
        TextView val = new TextView(ctx);
        val.setMinWidth((int) (44 * getResources().getDisplayMetrics().density));
        val.setText(valueText(i, s[i]));
        SeekBar sb = new SeekBar(ctx);
        sb.setMax((d[1] - d[0]) / d[2]);
        sb.setProgress((s[i] - d[0]) / d[2]);
        sb.setOnSeekBarChangeListener(new SeekBar.OnSeekBarChangeListener() {
            @Override
            public void onProgressChanged(SeekBar b, int p, boolean user) {
                int v = p * d[2] + d[0];
                val.setText(valueText(i, v));
                if (user && !refreshing) set(i, v);
            }

            @Override
            public void onStartTrackingTouch(SeekBar b) {
            }

            @Override
            public void onStopTrackingTouch(SeekBar b) {
            }
        });
        refreshers.add(() -> {
            sb.setProgress((s[i] - d[0]) / d[2]);
            val.setText(valueText(i, s[i]));
        });
        r.addView(val);
        r.addView(sb, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1));
        return r;
    }

    private View colorRow(Context ctx, int i) {
        LinearLayout r = new LinearLayout(ctx);
        r.setGravity(android.view.Gravity.CENTER_VERTICAL);
        View sw = new View(ctx);
        int px = (int) (22 * getResources().getDisplayMetrics().density);
        sw.setBackgroundColor(s[i]);
        r.addView(sw, new LinearLayout.LayoutParams(px, px));
        TextView l = new TextView(ctx);
        l.setText("  " + LABEL[i] + ":");
        l.setMinWidth((int) (120 * getResources().getDisplayMetrics().density));
        r.addView(l);
        EditText e = new EditText(ctx);
        e.setSingleLine();
        e.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS);
        e.setText(String.format("%08X", s[i]));
        e.addTextChangedListener(new android.text.TextWatcher() {
            public void beforeTextChanged(CharSequence a, int b, int c, int d) {
            }

            public void onTextChanged(CharSequence a, int b, int c, int d) {
            }

            public void afterTextChanged(android.text.Editable t) {
                if (refreshing) return;
                String h = t.toString().trim().replace("#", "");
                if (h.length() != 8 && h.length() != 6) return;
                try {
                    long v = Long.parseLong(h, 16);
                    if (h.length() == 6) v |= 0xFF000000L;
                    set(i, (int) v);
                    sw.setBackgroundColor(s[i]);
                } catch (NumberFormatException ignored) {
                }
            }
        });
        refreshers.add(() -> {
            e.setText(String.format("%08X", s[i]));
            sw.setBackgroundColor(s[i]);
        });
        r.addView(e, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1));
        return r;
    }

    // ------------------------------------------------------------------ presets del usuario

    private List<String[]> userPresets() {
        List<String[]> out = new ArrayList<>();
        String all = Library.prefs(getContext()).getString("sa_user", "");
        for (String ln : all.split("\n")) {
            int bar = ln.lastIndexOf('|');
            if (bar > 0) out.add(new String[]{ln.substring(0, bar), ln.substring(bar + 1)});
        }
        return out;
    }

    private static int[] parse(String csv) {
        int[] v = SevenPhases.defaults();
        String[] p = csv.split(",");
        for (int i = 0; i < Math.min(p.length, SETTINGS_IN_PRESET); i++) {
            try {
                v[i] = clamp(i, Integer.parseInt(p[i].trim()));
            } catch (NumberFormatException ignored) {
            }
        }
        return v;
    }

    private void writeUserPresets(List<String[]> list) {
        StringBuilder b = new StringBuilder();
        for (String[] p : list) b.append(p[0]).append('|').append(p[1]).append('\n');
        Library.prefs(getContext()).edit().putString("sa_user", b.toString()).apply();
    }

    private void savePresetDialog() {
        Context ctx = getContext();
        EditText name = new EditText(ctx);
        name.setSingleLine();
        name.setHint(Tr.s("Nombre", "Name"));
        new AlertDialog.Builder(ctx, android.R.style.Theme_DeviceDefault_Dialog_Alert)
                .setTitle(Tr.s("Guardar preset", "Save preset"))
                .setView(name)
                .setPositiveButton(Tr.s("Guardar", "Save"), (d, w) -> {
                    String n = name.getText().toString().replace("|", " ").replace("\n", " ").trim();
                    if (n.isEmpty()) return;
                    StringBuilder csv = new StringBuilder();
                    for (int i = 0; i < SETTINGS_IN_PRESET; i++) csv.append(i == 0 ? "" : ",").append(s[i]);
                    List<String[]> list = userPresets();
                    list.removeIf(p -> p[0].equals(n));
                    list.add(new String[]{n, csv.toString()});
                    writeUserPresets(list);
                    Toast.makeText(ctx, Tr.s("Guardado: ", "Saved: ") + n + Tr.s(" (reabre las opciones para verlo)", " (reopen the options to see it)"), Toast.LENGTH_SHORT).show();
                })
                .setNegativeButton(Tr.s("Cancelar", "Cancel"), null)
                .show();
    }

    private void deleteUserPreset(String n) {
        List<String[]> list = userPresets();
        list.removeIf(p -> p[0].equals(n));
        writeUserPresets(list);
    }
}
