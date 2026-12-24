package com.skinplay;

import androidx.media3.common.C;
import androidx.media3.exoplayer.audio.TeeAudioProcessor;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;

/**
 * Copia estéreo y sin tocar del audio decodificado (antes del EQ y del balance de la app), para el
 * analizador. Igual que {@link VisTap}, el audio llega antes de sonar: {@link #heardEnd()} dice
 * hasta qué cuadro se está oyendo ahora.
 */
public final class AnaTap implements TeeAudioProcessor.AudioBufferSink {
    public static final AnaTap INSTANCE = new AnaTap();

    static final int SIZE = 1 << 17, MASK = SIZE - 1; // ~2,7 s a 48 kHz
    private final float[] left = new float[SIZE], right = new float[SIZE];
    private long written;
    private int channels = 2, encoding = C.ENCODING_PCM_16BIT, rate = 44100;
    private int latencyFrames;
    private double heard = -1;
    private long lastNanos;

    /** Solo se copia mientras el analizador está en pantalla. */
    public volatile boolean enabled;

    private AnaTap() {}

    @Override
    public synchronized void flush(int sampleRateHz, int channelCount, int pcmEncoding) {
        rate = sampleRateHz > 0 ? sampleRateHz : 44100;
        channels = Math.max(1, channelCount);
        encoding = pcmEncoding;
        written = 0;
        heard = -1;
        latencyFrames = VisTap.estimateLatency(rate, channels);
    }

    @Override
    public void handleBuffer(ByteBuffer buffer) {
        if (!enabled) return;
        ByteBuffer b = buffer.duplicate().order(ByteOrder.LITTLE_ENDIAN);
        synchronized (this) {
            int ch = channels;
            if (encoding == C.ENCODING_PCM_FLOAT) {
                while (b.remaining() >= 4 * ch) {
                    int i = (int) (written++ & MASK);
                    float l = b.getFloat();
                    float r = ch > 1 ? b.getFloat() : l;
                    for (int c = 2; c < ch; c++) b.getFloat();
                    left[i] = l;
                    right[i] = r;
                }
            } else if (encoding == C.ENCODING_PCM_16BIT) {
                while (b.remaining() >= 2 * ch) {
                    int i = (int) (written++ & MASK);
                    float l = b.getShort() / 32768f;
                    float r = ch > 1 ? b.getShort() / 32768f : l;
                    for (int c = 2; c < ch; c++) b.getShort();
                    left[i] = l;
                    right[i] = r;
                }
            }
        }
    }

    public synchronized int sampleRate() {
        return rate;
    }

    public synchronized long written() {
        return written;
    }

    /** Cuadro que se está oyendo ahora (mismo reloj suavizado que el visualizador). */
    public synchronized long heardEnd() {
        long now = System.nanoTime();
        double target = written - latencyFrames;
        double dt = (now - lastNanos) / 1e9;
        lastNanos = now;
        if (heard < 0 || dt > 0.25 || Math.abs(target - heard) > rate * 0.6) {
            heard = target;
        } else {
            heard += dt * rate;
            heard += (target - heard) * Math.min(1, dt * 1.5);
        }
        long end = (long) heard;
        if (end > written) end = written;
        return end;
    }

    /** Copia los cuadros [from, from + n) a l y r. Falso si ya no están en el búfer. */
    public synchronized boolean copy(long from, int n, float[] l, float[] r) {
        if (from < 0 || from + n > written || written - from > SIZE) return false;
        for (int k = 0; k < n; k++) {
            int i = (int) ((from + k) & MASK);
            l[k] = left[i];
            r[k] = right[i];
        }
        return true;
    }
}
