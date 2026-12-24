package com.skinplay;

import android.graphics.Bitmap;
import android.os.SystemClock;

/**
 * Visualizador clásico de 76×16 px: analizador de espectro (19 barras con picos) u osciloscopio,
 * con los colores de viscolor.txt (0 fondo, 1 puntos, 2-17 barras de arriba a abajo,
 * 18-22 osciloscopio, 23 picos).
 */
public final class Vis {
    public static final int OFF = 0, SPECTRUM = 1, SCOPE = 2;
    public static final int W = 76, H = 16;
    private static final int N = 512, BARS = 19;

    public static final int[] DEFAULT_COLORS = {
            0x000000, 0x182129, 0xEF3110, 0xCE2910, 0xD65A00, 0xD66600, 0xD67300, 0xC67B08, 0xDEA518,
            0xD6B521, 0xBDDE29, 0x94DE21, 0x29CE10, 0x32BE10, 0x39B510, 0x319C08, 0x299400, 0x188408,
            0xFFFFFF, 0xD6D6DE, 0xB5BDBD, 0xA0AAAF, 0x949CA5, 0x969696};

    public final Bitmap bitmap = Bitmap.createBitmap(W, H, Bitmap.Config.ARGB_8888);
    private final int[] pix = new int[W * H];
    private final float[] samples = new float[N];
    private final float[] re = new float[N], im = new float[N], window = new float[N];
    private final int[] rev = new int[N];
    private final float[] cos = new float[N / 2], sin = new float[N / 2];

    private final float[] bars = new float[BARS], peaks = new float[BARS], peakHold = new float[BARS];
    private long lastFrame;
    private boolean visible; // hay algo que dibujar (si todo cayó a cero y está detenido, no)

    public Vis() {
        int bits = Integer.numberOfTrailingZeros(N);
        for (int i = 0; i < N; i++) {
            rev[i] = Integer.reverse(i) >>> (32 - bits);
            window[i] = (float) (0.5 - 0.5 * Math.cos(2 * Math.PI * i / (N - 1)));
        }
        for (int i = 0; i < N / 2; i++) {
            cos[i] = (float) Math.cos(-2 * Math.PI * i / N);
            sin[i] = (float) Math.sin(-2 * Math.PI * i / N);
        }
    }

    /**
     * Calcula un cuadro. {@code playing}: si no suena, las barras caen y el osciloscopio queda plano.
     * Devuelve falso si no hay nada que mostrar (el visor queda como en el skin).
     */
    public boolean update(int mode, boolean playing, int[] colors) {
        long now = SystemClock.uptimeMillis();
        float dt = lastFrame == 0 ? 0.03f : Math.min(0.2f, (now - lastFrame) / 1000f);
        lastFrame = now;
        boolean have = playing && VisTap.INSTANCE.read(samples);
        int[] col = colors != null && colors.length >= 24 ? colors : DEFAULT_COLORS;

        // Fondo con puntos
        int bg = 0xFF000000 | col[0], dot = 0xFF000000 | col[1];
        for (int y = 0; y < H; y++)
            for (int x = 0; x < W; x++)
                pix[y * W + x] = (x % 2 == 0 && y % 2 == 1) ? dot : bg;

        if (mode == SPECTRUM) {
            float[] target = new float[BARS];
            if (have) spectrum(target);
            boolean any = false;
            for (int i = 0; i < BARS; i++) {
                // Sube al instante, cae ~45 px/s; el pico espera un poco y cae más lento
                bars[i] = Math.max(target[i], bars[i] - 45 * dt);
                if (bars[i] >= peaks[i]) {
                    peaks[i] = bars[i];
                    peakHold[i] = 0.35f;
                } else if ((peakHold[i] -= dt) <= 0) {
                    peaks[i] = Math.max(0, peaks[i] - 14 * dt);
                }
                if (bars[i] > 0.01f || peaks[i] > 0.5f) any = true;
                int h = Math.round(bars[i]);
                int x0 = i * 4;
                for (int y = H - h; y < H; y++) {
                    int c = 0xFF000000 | col[2 + y];
                    for (int x = x0; x < x0 + 3; x++) pix[y * W + x] = c;
                }
                int py = H - Math.round(peaks[i]);
                if (peaks[i] >= 1 && py >= 0 && py < H) {
                    int c = 0xFF000000 | col[23];
                    for (int x = x0; x < x0 + 3; x++) pix[py * W + x] = c;
                }
            }
            visible = any || have;
        } else if (mode == SCOPE) {
            int prev = -1;
            for (int x = 0; x < W; x++) {
                float s = have ? samples[x * N / W] : 0;
                int y = Math.max(0, Math.min(H - 1, Math.round(7.5f - s * 8 * 1.6f)));
                int a = prev < 0 ? y : Math.min(prev, y), b = prev < 0 ? y : Math.max(prev, y);
                for (int yy = a; yy <= b; yy++) {
                    int d = (int) (Math.abs(yy - 7.5f) / 2f);
                    pix[yy * W + x] = 0xFF000000 | col[18 + Math.min(4, d)];
                }
                prev = y;
            }
            visible = have;
        } else {
            visible = false;
        }
        if (visible) bitmap.setPixels(pix, 0, W, 0, 0, W, H);
        return visible;
    }

    private void spectrum(float[] out) {
        for (int i = 0; i < N; i++) {
            re[rev[i]] = samples[i] * window[i];
            im[rev[i]] = 0;
        }
        for (int size = 2; size <= N; size <<= 1) {
            int half = size >> 1, step = N / size;
            for (int i = 0; i < N; i += size) {
                for (int j = 0; j < half; j++) {
                    float wr = cos[j * step], wi = sin[j * step];
                    int a = i + j, b = a + half;
                    float tr = re[b] * wr - im[b] * wi, ti = re[b] * wi + im[b] * wr;
                    re[b] = re[a] - tr;
                    im[b] = im[a] - ti;
                    re[a] += tr;
                    im[a] += ti;
                }
            }
        }
        int rate = VisTap.INSTANCE.sampleRate();
        double fLo = 50, fHi = Math.min(16000, rate / 2.0);
        for (int i = 0; i < BARS; i++) {
            double f0 = fLo * Math.pow(fHi / fLo, i / (double) BARS);
            double f1 = fLo * Math.pow(fHi / fLo, (i + 1) / (double) BARS);
            int k0 = Math.max(1, (int) (f0 * N / rate));
            int k1 = Math.max(k0 + 1, (int) Math.ceil(f1 * N / rate));
            float mag = 0;
            for (int k = k0; k < k1 && k < N / 2; k++) mag = Math.max(mag, (float) Math.hypot(re[k], im[k]));
            double db = 20 * Math.log10(mag / (N / 4.0) + 1e-9);
            double fc = Math.sqrt(f0 * f1);
            db += 3 * Math.log(fc / 1000) / Math.log(2); // los agudos tienen menos energía: se compensan
            float h = (float) ((db + 54) / 54 * H);
            out[i] = Math.max(0, Math.min(H, h));
        }
    }
}
