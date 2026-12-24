package com.skinplay;

import android.content.Context;
import android.content.SharedPreferences;

import androidx.media3.common.MediaItem;
import androidx.media3.common.Player;

import java.io.BufferedReader;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.InputStreamReader;
import java.io.OutputStreamWriter;
import java.io.Writer;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * Guarda la cola (archivo), la pista y la posición (preferencias) para que al volver a abrir la app
 * aparezca lo último que sonaba, en pausa.
 */
final class QueueStore {
    private static final ExecutorService IO = Executors.newSingleThreadExecutor();
    private static final String FILE = "queue.txt";

    private QueueStore() {}

    /** Lista de la cola: solo cuando cambia (puede tener miles de pistas). */
    static void saveQueue(Context c, Player p) {
        int n = p.getMediaItemCount();
        List<String> uris = new ArrayList<>(n);
        for (int i = 0; i < n; i++) uris.add(p.getMediaItemAt(i).mediaId);
        File f = new File(c.getFilesDir(), FILE);
        IO.execute(() -> {
            File tmp = new File(f.getPath() + ".tmp");
            try (Writer w = new OutputStreamWriter(new FileOutputStream(tmp), StandardCharsets.UTF_8)) {
                for (String u : uris) w.write(u + "\n");
            } catch (Exception e) {
                return;
            }
            tmp.renameTo(f);
        });
        savePosition(c, p);
    }

    /** Pista actual, posición y modos: es poco, se guarda seguido. */
    static void savePosition(Context c, Player p) {
        if (p.getMediaItemCount() == 0) return;
        Library.prefs(c).edit()
                .putInt("q_index", p.getCurrentMediaItemIndex())
                .putLong("q_pos", Math.max(0, p.getCurrentPosition()))
                .putBoolean("q_shuffle", p.getShuffleModeEnabled())
                .putInt("q_repeat", p.getRepeatMode())
                .apply();
    }

    static final class Saved {
        final List<MediaItem> items;
        final int index;
        final long position;
        final boolean shuffle;
        final int repeat;

        Saved(List<MediaItem> items, int index, long position, boolean shuffle, int repeat) {
            this.items = items;
            this.index = index;
            this.position = position;
            this.shuffle = shuffle;
            this.repeat = repeat;
        }
    }

    /** Lee lo guardado (con la biblioteca ya cargada); null si no hay nada que reanudar. */
    static Saved load(Context c) {
        File f = new File(c.getFilesDir(), FILE);
        if (!f.exists()) return null;
        SharedPreferences pr = Library.prefs(c);
        int savedIdx = pr.getInt("q_index", 0);
        long pos = pr.getLong("q_pos", 0);
        List<MediaItem> items = new ArrayList<>();
        int index = 0;
        boolean currentFound = false;
        try (BufferedReader r = new BufferedReader(new InputStreamReader(new FileInputStream(f), StandardCharsets.UTF_8))) {
            String ln;
            int i = 0;
            while ((ln = r.readLine()) != null) {
                Track t = Library.get(ln.trim());
                if (i == savedIdx) {
                    index = items.size();
                    currentFound = t != null;
                }
                if (t != null) items.add(PlaybackService.toItem(t));
                i++;
            }
        } catch (Exception e) {
            return null;
        }
        if (items.isEmpty()) return null;
        if (index >= items.size()) index = items.size() - 1;
        if (!currentFound) pos = 0; // la pista ya no existe: la siguiente, desde el inicio
        return new Saved(items, index, pos, pr.getBoolean("q_shuffle", false), pr.getInt("q_repeat", Player.REPEAT_MODE_OFF));
    }
}
