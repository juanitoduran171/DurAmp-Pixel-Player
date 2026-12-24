package com.skinplay;

import android.media.AudioFormat;
import android.media.AudioTrack;

import androidx.media3.common.C;
import androidx.media3.exoplayer.audio.TeeAudioProcessor;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;

/**
 * Copia (sin modificarlo) el audio decodificado que el reproductor manda a la salida, para el
 * visualizador. No usa el micrófono: el reproductor le entrega el PCM antes de llegar al AudioTrack.
 *
 * Como el audio se copia antes de sonar, la lectura se retrasa lo que tarda en salir
 * (búfer del AudioTrack de ExoPlayer, 250-750 ms, más la latencia del equipo).
 */
public final class VisTap implements TeeAudioProcessor.AudioBufferSink {
    public static final VisTap INSTANCE = new VisTap();

    private static final int SIZE = 1 << 16, MASK = SIZE - 1;
    private final float[] ring = new float[SIZE];
    private long written;
    private int channels = 2, encoding = C.ENCODING_PCM_16BIT, rate = 44100;
    private int latencyFrames;

    // Reloj de lo que se está oyendo: avanza con el tiempo real entre cuadros y se corrige
    // despacio hacia (escrito - latencia), porque el reproductor entrega el audio en tandas.
    private double heard = -1;
    private long lastReadNanos;

    /** Solo se copia mientras el visor está en pantalla. */
    public volatile boolean enabled;

    private VisTap() {}

    @Override
    public synchronized void flush(int sampleRateHz, int channelCount, int pcmEncoding) {
        rate = sampleRateHz > 0 ? sampleRateHz : 44100;
        channels = Math.max(1, channelCount);
        encoding = pcmEncoding;
        written = 0;
        heard = -1;
        latencyFrames = estimateLatency(rate, channels);
    }

    /** Igual que DefaultAudioTrackBufferSizeProvider: 4 × mínimo, entre 250 y 750 ms; más ~50 ms del equipo. */
    private static int estimateLatency(int rate, int channels) {
        int cfg = channels == 1 ? AudioFormat.CHANNEL_OUT_MONO : AudioFormat.CHANNEL_OUT_STEREO;
        int outCh = channels == 1 ? 1 : 2;
        int frameBytes = 2 * outCh;
        int min = AudioTrack.getMinBufferSize(rate, cfg, AudioFormat.ENCODING_PCM_16BIT);
        long bytes = min > 0 ? min * 4L : rate * frameBytes / 4;
        long lo = rate * frameBytes / 4, hi = rate * frameBytes * 3L / 4;
        bytes = Math.max(lo, Math.min(hi, bytes));
        return (int) (bytes / frameBytes + rate / 20);
    }

    @Override
    public void handleBuffer(ByteBuffer buffer) {
        if (!enabled) return;
        ByteBuffer b = buffer.duplicate().order(ByteOrder.LITTLE_ENDIAN);
        synchronized (this) {
            int ch = channels;
            if (encoding == C.ENCODING_PCM_FLOAT) {
                while (b.remaining() >= 4 * ch) {
                    float sum = 0;
                    for (int c = 0; c < ch; c++) sum += b.getFloat();
                    ring[(int) (written++ & MASK)] = sum / ch;
                }
            } else if (encoding == C.ENCODING_PCM_16BIT) {
                while (b.remaining() >= 2 * ch) {
                    float sum = 0;
                    for (int c = 0; c < ch; c++) sum += b.getShort();
                    ring[(int) (written++ & MASK)] = sum / (ch * 32768f);
                }
            }
        }
    }

    public synchronized int sampleRate() {
        return rate;
    }

    /** Copia en {@code out} las últimas muestras que se están oyendo ahora. Falso si aún no hay. */
    public synchronized boolean read(float[] out) {
        long now = System.nanoTime();
        double target = written - latencyFrames;
        double dt = (now - lastReadNanos) / 1e9;
        lastReadNanos = now;
        if (heard < 0 || dt > 0.25 || Math.abs(target - heard) > rate * 0.6) {
            heard = target; // arranque, regreso de pausa o salto
        } else {
            heard += dt * rate;
            heard += (target - heard) * Math.min(1, dt * 1.5); // corrección suave (~0,7 s)
        }
        long end = (long) heard;
        if (end > written) end = written;
        if (end < out.length) return false;
        long start = end - out.length;
        for (int i = 0; i < out.length; i++) out[i] = ring[(int) ((start + i) & MASK)];
        return true;
    }
}
