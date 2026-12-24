package com.skinplay;

import android.content.Context;
import android.content.SharedPreferences;

import androidx.media3.common.C;
import androidx.media3.common.audio.AudioProcessor;
import androidx.media3.common.audio.BaseAudioProcessor;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;

/**
 * Ecualizador de 10 bandas (las del reproductor clásico) + preamplificador + balance, aplicado
 * al audio dentro del reproductor (filtros "peaking" RBJ). Los ajustes son globales: la pantalla los
 * cambia y el procesador los toma en el siguiente bloque de audio.
 */
public final class EqProcessor extends BaseAudioProcessor {
    public static final int[] FREQS = {60, 170, 310, 600, 1000, 3000, 6000, 12000, 14000, 16000};
    public static final float MAX_DB = 12f;
    private static final float Q = 1.41f; // ~1 octava

    // ---- Ajustes compartidos (pantalla ↔ audio) ----
    public static volatile boolean enabled;
    public static final float[] gains = new float[10]; // dB, -12..+12
    public static volatile float preamp;               // dB
    public static volatile float balance;              // -1 (izq.) .. +1 (der.)
    private static volatile int version;
    private static boolean loaded;

    public static void changed() {
        version++;
    }

    public static synchronized void load(Context c) {
        if (loaded) return;
        loaded = true;
        SharedPreferences p = Library.prefs(c);
        enabled = p.getBoolean("eq_on", false);
        preamp = p.getFloat("eq_pre", 0);
        balance = p.getFloat("balance", 0);
        for (int i = 0; i < 10; i++) gains[i] = p.getFloat("eq_g" + i, 0);
        changed();
    }

    public static void save(Context c) {
        SharedPreferences.Editor e = Library.prefs(c).edit()
                .putBoolean("eq_on", enabled).putFloat("eq_pre", preamp).putFloat("balance", balance);
        for (int i = 0; i < 10; i++) e.putFloat("eq_g" + i, gains[i]);
        e.apply();
    }

    // ---- Procesamiento ----
    private int seen = -1;
    private int channels, rate;
    private boolean useEq;
    private float pre = 1, gainL = 1, gainR = 1;
    private final float[] b0 = new float[10], b1 = new float[10], b2 = new float[10], a1 = new float[10], a2 = new float[10];
    private final boolean[] active = new boolean[10];
    private float[][] x1, x2, y1, y2; // [canal][banda]

    @Override
    protected AudioFormat onConfigure(AudioFormat in) {
        if (in.encoding != C.ENCODING_PCM_16BIT && in.encoding != C.ENCODING_PCM_FLOAT) {
            return AudioFormat.NOT_SET; // otro formato: no se toca (sin EQ ni balance) en vez de fallar
        }
        channels = in.channelCount;
        rate = in.sampleRate;
        x1 = new float[channels][10];
        x2 = new float[channels][10];
        y1 = new float[channels][10];
        y2 = new float[channels][10];
        seen = -1;
        return in; // mismo formato: solo cambia el contenido
    }

    private void updateCoefficients() {
        seen = version;
        useEq = enabled;
        pre = useEq ? (float) Math.pow(10, preamp / 20) : 1;
        float b = balance;
        gainL = b > 0 ? 1 - b : 1;
        gainR = b < 0 ? 1 + b : 1;
        for (int i = 0; i < 10; i++) {
            float db = gains[i];
            active[i] = useEq && Math.abs(db) > 0.05f && FREQS[i] < rate * 0.45f;
            if (!active[i]) continue;
            double A = Math.pow(10, db / 40);
            double w0 = 2 * Math.PI * FREQS[i] / rate;
            double alpha = Math.sin(w0) / (2 * Q), cos = Math.cos(w0);
            double a0 = 1 + alpha / A;
            b0[i] = (float) ((1 + alpha * A) / a0);
            b1[i] = (float) ((-2 * cos) / a0);
            b2[i] = (float) ((1 - alpha * A) / a0);
            a1[i] = (float) ((-2 * cos) / a0);
            a2[i] = (float) ((1 - alpha / A) / a0);
        }
    }

    @Override
    public void queueInput(ByteBuffer in) {
        if (seen != version) updateCoefficients();
        int size = in.remaining();
        if (size == 0) return;
        ByteBuffer out = replaceOutputBuffer(size);
        in.order(ByteOrder.LITTLE_ENDIAN);
        boolean flt = inputAudioFormat.encoding == C.ENCODING_PCM_FLOAT;
        int bytes = flt ? 4 : 2;
        int ch = 0;
        while (in.remaining() >= bytes) {
            float s = flt ? in.getFloat() : in.getShort() / 32768f;
            if (useEq) {
                s *= pre;
                float[] cx1 = x1[ch], cx2 = x2[ch], cy1 = y1[ch], cy2 = y2[ch];
                for (int i = 0; i < 10; i++) {
                    if (!active[i]) continue;
                    float y = b0[i] * s + b1[i] * cx1[i] + b2[i] * cx2[i] - a1[i] * cy1[i] - a2[i] * cy2[i];
                    cx2[i] = cx1[i];
                    cx1[i] = s;
                    cy2[i] = cy1[i];
                    cy1[i] = y;
                    s = y;
                }
            }
            if (channels >= 2) {
                if (ch == 0) s *= gainL;
                else if (ch == 1) s *= gainR;
            }
            if (flt) {
                out.putFloat(s);
            } else {
                int v = Math.round(s * 32768f);
                out.putShort((short) (v > 32767 ? 32767 : v < -32768 ? -32768 : v));
            }
            if (++ch == channels) ch = 0;
        }
        in.position(in.limit());
        out.flip();
    }

    @Override
    protected void onFlush(StreamMetadata streamMetadata) {
        if (x1 == null) return;
        for (int c = 0; c < channels; c++) {
            java.util.Arrays.fill(x1[c], 0);
            java.util.Arrays.fill(x2[c], 0);
            java.util.Arrays.fill(y1[c], 0);
            java.util.Arrays.fill(y2[c], 0);
        }
    }
}
