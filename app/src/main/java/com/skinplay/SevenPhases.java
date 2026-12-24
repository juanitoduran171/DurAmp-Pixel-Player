package com.skinplay;

/*
 * Port a Java del motor de "Spectrum Analyzer" de Seven Phases (v1.09):
 * https://github.com/seven-phases/spectrum-analyzer
 *
 * The MIT License (MIT)
 * Copyright (c) 2008-2015 Max Mikhailov
 *
 * Permission is hereby granted, free of charge, to any person obtaining a copy of this software and
 * associated documentation files (the "Software"), to deal in the Software without restriction,
 * including without limitation the rights to use, copy, modify, merge, publish, distribute,
 * sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is
 * furnished to do so, subject to the following conditions:
 *
 * The above copyright notice and this permission notice shall be included in all copies or
 * substantial portions of the Software.
 *
 * THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT
 * NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND
 * NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES
 * OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN
 * CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
 */

/**
 * Motor del analizador, Java puro (sin Android) para poder compararlo contra el C++ original.
 *
 * <p>Se respeta el orden de las operaciones y la precisión del original (float en los filtros y
 * acumuladores, double en la conversión a dB), así que con la misma entrada da los mismos valores.
 * Corresponde a src/analyzer.h (Analyzer), libraries/sp (filtros, Meter, Averager) y a
 * Display::poll de src/sa.display.h.
 */
public final class SevenPhases {

    // ------------------------------------------------------------------ ajustes (sa.settings.h)

    public static final int INPUT_CHANNEL = 0, PEAK_ENABLE = 1, PEAK_DECAY = 2, AVRG_ENABLE = 3, AVRG_TIME = 4,
            AVRG_BAR_TYPE = 5, AVRG_BAR_SIZE = 6, HOLD_ENABLE = 7, HOLD_INFINITE = 8, HOLD_TIME = 9,
            HOLD_DECAY = 10, HOLD_BAR_TYPE = 11, HOLD_BAR_SIZE = 12, LEVEL_CEIL = 13, LEVEL_RANGE = 14,
            LEVEL_GRID = 15, FREQ_GRID_TYPE = 16, BANDS_PER_OCTAVE = 17, AVRG_SLOPE = 18,
            PEAK_COLOR = 19, HOLD_COLOR = 20, AVRG_COLOR = 21, GRID_BORDER_COLOR = 22, GRID_LINE_COLOR = 23,
            GRID_LABEL_COLOR = 24, BKG_TOP_COLOR = 25, BKG_BOTTOM_COLOR = 26, COUNT = 27;
    public static final int COLORS_INDEX = PEAK_COLOR, SETTINGS_IN_PRESET = COLORS_INDEX;

    /** {min, max, paso, por defecto} de cada ajuste. */
    public static final int[][] DESC = {
            {0, 3, 1, 2},          // Channel: Left, Right, Both, Mix
            {0, 1, 1, 1},          // Peak On
            {1, 60, 1, 15},        // Peak Decay dB/s
            {0, 1, 1, 1},          // Average On
            {100, 20000, 100, 3000}, // Average Time ms
            {0, 2, 1, 1},          // Average Show As: Bars, Curve, Curve Fill
            {1, 4, 1, 3},          // Average Size px
            {0, 1, 1, 1},          // Hold On
            {0, 1, 1, 0},          // Hold Infinite
            {0, 20000, 100, 2000}, // Hold Time ms
            {1, 60, 1, 3},         // Hold Decay dB/s
            {0, 2, 1, 1},          // Hold Show As
            {1, 4, 1, 2},          // Hold Size px
            {-80, 20, 1, 3},       // Ceiling dB
            {10, 120, 1, 51},      // Range dB
            {2, 12, 1, 5},         // Grid dB
            {0, 1, 1, 0},          // Freq. Grid: Decade, Octave
            {0, 2, 1, 2},          // Bands/Octave: 3, 4, 6
            {-6, 12, 1, 0},        // Slope (×0,5 dB/oct)
            {0, 0, 0, 0xCC2080F0}, // Peak
            {0, 0, 0, 0x99FFFFFF}, // Peak Hold
            {0, 0, 0, 0xEBC0C0C0}, // Average
            {0, 0, 0, 0x5EFFFFFF}, // Grid Border
            {0, 0, 0, 0x21FFFFFF}, // Grid Line
            {0, 0, 0, 0x8FFFFFFF}, // Grid Label
            {0, 0, 0, 0xFF505050}, // Background A
            {0, 0, 0, 0xFF101010}, // Background B
    };

    public static final String[] PRESET_NAMES = {"Ancient", "Medieval", "Modern 1", "Modern 2",
            ".2 Short RMS, Slow Peak", ".2 Long RMS, Fast Peak", "Broken Pixels", "Modern Fill Me"};
    public static final int[][] PRESETS = {
            {0, 1, 12, 0, 6000, 0, 4, 1, 0, 3000, 3, 0, 4, 0, 42, 10, 1, 0, 0},
            {0, 1, 18, 1, 2000, 0, 4, 1, 0, 6000, 2, 0, 3, -3, 48, 6, 1, 1, 0},
            {2, 1, 15, 1, 3000, 1, 3, 1, 0, 2000, 3, 1, 2, -2, 52, 5, 0, 2, 0},
            {2, 1, 20, 1, 500, 1, 3, 1, 0, 0, 2, 1, 2, -2, 52, 5, 0, 2, 0},
            {2, 0, 18, 1, 500, 1, 2, 1, 0, 0, 2, 1, 2, -3, 48, 6, 1, 2, 0},
            {2, 0, 15, 1, 6000, 1, 2, 1, 0, 0, 15, 1, 2, -3, 48, 6, 1, 2, 0},
            {3, 0, 12, 1, 500, 0, 4, 1, 0, 4000, 48, 0, 4, -3, 54, 12, 1, 2, 0},
            {2, 0, 24, 1, 4000, 2, 2, 1, 0, 0, 12, 2, 2, -2, 52, 5, 0, 2, 3},
    };

    public static int[] defaults() {
        int[] v = new int[COUNT];
        for (int i = 0; i < COUNT; i++) v[i] = DESC[i][3];
        return v;
    }

    public static int clamp(int i, int v) {
        if (i >= COLORS_INDEX) return v;
        return Math.max(DESC[i][0], Math.min(DESC[i][1], v));
    }

    public static final int[] BPO = {3, 4, 6};

    // ------------------------------------------------------------------ constantes (sp/base.h, config)

    static final double PI = 3.14159265358979323846;
    static final double LN2 = 0.69314718055994530942;
    static final double LN10 = 2.30258509299404568402;
    static final double ADN = 1e-10;              // anti-denormal, -200 dB
    static final float ADN_F = (float) ADN;
    public static final int POLL_TIME = 48;       // ms
    public static final int INF_EDGE = -200;      // dB
    public static final int MAX_BANDS = 64, FRAME_SIZE = 256;

    static double g2dB(double v) { return (20 / LN10) * Math.log(v); }
    static double dB2g(double v) { return Math.exp((LN10 / 20) * v); }

    // ------------------------------------------------------------------ Analyzer (src/analyzer.h)

    private final int maxFilters = MAX_BANDS;   // band[MaxBands / 4] grupos de 4
    private final float[] k0 = new float[maxFilters], k1 = new float[maxFilters], k2 = new float[maxFilters];
    private final float[] em = new float[maxFilters];
    private final float[][] za = new float[2][maxFilters], zb = new float[2][maxFilters]; // z[0], z[1] por canal
    private final float[] bp = new float[maxFilters], ba = new float[maxFilters];         // b.p, b.a
    private final float[] dp = new float[maxFilters], da = new float[maxFilters];         // peak[].p, peak[].a
    private final float[] zlp = new float[2];
    private int counter;
    private boolean clear;
    public double freqMin, freqMax;
    public int nBands;
    private int nFilters; // nBandsPadded() * 4

    public SevenPhases() {
        reset();
    }

    private void reset() {
        counter = 1;
        clear = true;
        java.util.Arrays.fill(k0, 0);
        java.util.Arrays.fill(k1, 0);
        java.util.Arrays.fill(k2, 0);
        java.util.Arrays.fill(em, 0);
        for (int c = 0; c < 2; c++) {
            java.util.Arrays.fill(za[c], 0);
            java.util.Arrays.fill(zb[c], 0);
        }
        java.util.Arrays.fill(bp, 0);
        java.util.Arrays.fill(ba, 0);
        java.util.Arrays.fill(dp, 0);
        java.util.Arrays.fill(da, 0);
        zlp[0] = zlp[1] = 0;
    }

    private int nBandsPadded() {
        return (1 + nBands + (4 - 1)) / 4; // hay nBands + 1 filtros
    }

    private static double emphasis(int bpo, double f, double fedg) {
        double base = 1.025; // +0.21dB
        f = f * (1 / fedg);
        if (bpo == 6) return base + 2.2 * f * f * f - 1.25 * f * f * f * f * f;
        return base + f * f;
    }

    /** sp::twoPoleLPCoeffs: los coeficientes se guardan en float y k0 se calcula con los ya redondeados. */
    private void setCoeffs(int n, double fs, double f, double q, double prewrap) {
        double w = 2 * PI * f / fs;
        double y = Math.sin(w) / (q * (1 + Math.cos(w * prewrap)));
        double a = 1 / (1 + y);
        k2[n] = (float) (a * (y - 1));
        k1[n] = (float) (a * 2 * Math.cos(w));
        k0[n] = (float) ((.5 / q) * (1 - k1[n] - k2[n]));
    }

    public void update(double fs, int bpo) {
        nBands = 0;
        reset();

        final double fmin = 22;
        final double fmax = 29000;

        double f = 15.625;
        double k = Math.exp(LN2 * (1. / bpo));

        while (f < fmin) f *= k;
        freqMin = f;

        double fanc = 1000;
        double fedg = .94 * .5 * fs;

        int i = (int) (.5 + Math.log(fedg / (fanc * Math.sqrt(k))) / Math.log(k));
        double fli = 1 / (fanc * Math.pow(k, i)); // 1/flast
        double r = (1 - (fedg / Math.sqrt(k)) * fli) * fli * fli;

        double ferr = 1;
        switch (bpo) {
            case 3: ferr = .904; break;
            case 4: ferr = .905; break;
            case 6: ferr = .909; break;
        }

        int n = 0;
        double ff = (f / Math.sqrt(k)) * (1 - r * f * f);
        for (;;) {
            setCoeffs(n, fs, ff, 2 * bpo, ferr);
            double e = emphasis(bpo, ff, fedg);
            em[n] = (float) (e * e); // ! se usan pico y promedio al cuadrado

            ff = f * Math.sqrt(k) * (1 - r * f * f);
            if ((ff > (fedg + 1)) || (ff > fmax)) break;

            nBands = ++n;
            freqMax = f;
            f *= k;
        }
        nFilters = nBandsPadded() * 4;
    }

    public static final int LEFT = 0, RIGHT = 1, BOTH = 2, MIX = 3;

    /**
     * Procesa {@code samples} cuadros (como Analyzer::process). {@code l} y {@code r} desde {@code off};
     * con audio mono se pasa el mismo arreglo en los dos.
     */
    public void process(float[] l, float[] r, int off, int samples, int channels) {
        int n = FRAME_SIZE;
        while (samples > 0) {
            int m = n < samples ? n : samples;
            switch (channels) {
                case LEFT: frame1(l, null, off, m); break;
                case RIGHT: frame1(r, null, off, m); break;
                case MIX: frame1(l, r, off, m); break;
                default: frame2(l, r, off, m); break;
            }
            off += n;
            samples -= n;
        }
    }

    private void frame2(float[] l, float[] r, int off, int samples) {
        final int n = nFilters;
        final float[] za0 = za[0], zb0 = zb[0], za1 = za[1], zb1 = zb[1];
        for (int i = 0; i < samples; i++) {
            float x0 = l[off + i] + ADN_F, x1 = r[off + i] + ADN_F;   // ZeroLP::tick(in + adn)
            float in0 = x0 + zlp[0];
            zlp[0] = x0;
            float in1 = x1 + zlp[1];
            zlp[1] = x1;
            float prev0 = 0, prev1 = 0;
            for (int m = 0; m < n; m++) {
                // TwoPoleLPSAx::tick (salida retrasada una muestra)
                float x = za0[m];
                za0[m] = in0 * k0[m] + x * k1[m] + zb0[m] * k2[m];
                zb0[m] = x;
                float y = x - prev0; // interband: este pasabajos menos el anterior
                prev0 = x;
                float yy = y * y;
                bp[m] = Math.max(bp[m], yy);
                ba[m] = ba[m] + yy;

                x = za1[m];
                za1[m] = in1 * k0[m] + x * k1[m] + zb1[m] * k2[m];
                zb1[m] = x;
                y = x - prev1;
                prev1 = x;
                yy = y * y;
                bp[m] = Math.max(bp[m], yy);
                ba[m] = ba[m] + yy;
            }
        }
        savePeaks(n, 2 * samples);
    }

    private void frame1(float[] a, float[] b, int off, int samples) {
        final int n = nFilters;
        final float[] z0 = za[0], z1 = zb[0];
        for (int i = 0; i < samples; i++) {
            float in = a[off + i];
            if (b != null) in = (in + b[off + i]) * .5f;
            float x0 = in + ADN_F;
            in = x0 + zlp[0];
            zlp[0] = x0;
            float prev = 0;
            for (int m = 0; m < n; m++) {
                float x = z0[m];
                z0[m] = in * k0[m] + x * k1[m] + z1[m] * k2[m];
                z1[m] = x;
                float y = x - prev;
                prev = x;
                float yy = y * y;
                bp[m] = Math.max(bp[m], yy);
                ba[m] = ba[m] + yy;
            }
        }
        savePeaks(n, samples);
    }

    private synchronized void savePeaks(int n, int samples) {
        if (clear) {
            clear = false;
            counter = samples;
            for (int i = 0; i < n; i++) {
                float e = em[i];
                dp[i] = bp[i] * e;
                da[i] = ba[i] * e;
                bp[i] = 0;
                ba[i] = 0;
            }
        } else {
            counter += samples;
            for (int i = 0; i < n; i++) {
                float e = em[i];
                dp[i] = Math.max(dp[i], bp[i] * e);
                da[i] = da[i] + ba[i] * e;
                bp[i] = 0;
                ba[i] = 0;
            }
        }
    }

    /** Copia picos y sumas (índice 0 = el filtro de abajo, sin banda); devuelve cuántas muestras sumó. */
    public synchronized int readPeaks(float[] p, float[] a) {
        System.arraycopy(dp, 0, p, 0, nFilters);
        System.arraycopy(da, 0, a, 0, nFilters);
        clear = true;
        return counter;
    }

    // ------------------------------------------------------------------ Display::poll (sa.display.h)

    /** sp::Meter (todo en dB y ms). */
    public static final class Meter {
        public double peak = INF_EDGE, hold = INF_EDGE;
        private int holdTime;

        void tick(double value, int pdecay, int hinf, int hhold, int hdecay) {
            peak -= pdecay * (.001 * POLL_TIME);
            if (peak < value) peak = value;
            if (holdTime > 0) holdTime -= POLL_TIME;
            else hold -= (hinf == 0 ? 1 : 0) * hdecay * (.001 * POLL_TIME);
            if (hold < value) {
                hold = value;
                holdTime = hhold;
            }
        }

        void reset() { hold = peak = INF_EDGE; }
    }

    /** sp::Averager&lt;N&gt; con su retardo circular (AveragerDelay), igual que el original. */
    static final class Averager {
        static final int CAPACITY = (20000 / POLL_TIME) + 1;
        private final double[] data = new double[CAPACITY];
        private int in_, out_; // índices en data
        private int size;
        private double value;

        Averager() { delaySize(0); }

        private void delaySize(int s) {
            in_ = 0;
            out_ = s;
            java.util.Arrays.fill(data, 0);
        }

        private void incSize(double in) {
            if (--in_ < 0) in_ += CAPACITY;
            data[in_] = in;
        }

        private double decSize() {
            if (--out_ < 0) out_ += CAPACITY;
            return data[out_];
        }

        double tick(double in, double inf, int size_) {
            resize(size_);
            value += in;
            incSize(in);
            value -= decSize();
            return (value > (inf * size * 10000)) ? (value / size) : inf;
        }

        private void resize(int size_) {
            if (size_ > CAPACITY) size_ = CAPACITY;
            int n = size_ - size;
            if (n < 0) {
                while (++n <= 0) value -= decSize();
            } else {
                double current = (size != 0) ? (value / size) : 0;
                while (--n >= 0) {
                    value += current;
                    incSize(current);
                }
            }
            size = size_;
        }

        void clear() {
            value = 0;
            java.util.Arrays.fill(data, 0);
        }
    }

    /** Lo que se dibuja (DrawData) y los promedios de Display. */
    public static final class Display {
        public final Meter[] peak = new Meter[MAX_BANDS];
        public final double[] avrg = new double[MAX_BANDS];
        public double freqMin, freqMax;
        public int nBands;
        private final Averager[] avrf = new Averager[MAX_BANDS];
        private final float[] p = new float[MAX_BANDS], a = new float[MAX_BANDS];

        public Display() {
            for (int i = 0; i < MAX_BANDS; i++) {
                peak[i] = new Meter();
                avrf[i] = new Averager();
            }
        }

        /** Display::settingsChanged: si cambió el número de bandas, se reinicia. */
        public void settingsChanged(SevenPhases an) {
            freqMin = an.freqMin;
            freqMax = an.freqMax;
            int n = an.nBands;
            if (n != nBands) {
                nBands = n;
                reset();
            }
        }

        /** Doble toque en el original: reinicia picos, retención y promedios. */
        public void reset() {
            for (int i = 0; i < nBands; i++) {
                peak[i].reset();
                avrf[i].clear();
            }
        }

        public void poll(SevenPhases an, int[] s) {
            final double scale = 1. / an.readPeaks(p, a);
            final double inf_ = dB2g(INF_EDGE);
            final double inf = inf_ * inf_;
            final int size = s[AVRG_TIME] / POLL_TIME;
            final double slope = 10. / nBands * s[AVRG_SLOPE];
            final double outset = 6 - .5 * nBands * slope;
            for (int i = 0; i < nBands; i++) {
                peak[i].tick(.5 * g2dB(p[i + 1] + inf), s[PEAK_DECAY], s[HOLD_INFINITE], s[HOLD_TIME], s[HOLD_DECAY]);
                double av = a[i + 1] * scale;
                av = g2dB(avrf[i].tick(av, inf, size));
                avrg[i] = .5 * (outset + av + slope * i);
            }
        }
    }
}
