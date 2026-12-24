package com.skinplay;

import android.content.ContentUris;
import android.content.Context;
import android.content.SharedPreferences;
import android.database.Cursor;
import android.net.Uri;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.provider.MediaStore;
import android.text.TextUtils;

import java.io.File;
import java.text.Collator;
import java.util.ArrayList;
import java.util.Collections;
import java.util.Comparator;
import java.util.HashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.TreeMap;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * Biblioteca de música: lee de MediaStore solo los archivos dentro de la carpeta elegida
 * y los agrupa por artista, género y carpeta. Guarda también el historial de reproducción.
 */
public final class Library {
    public static final int ARTIST = 0, GENRE = 1, FOLDER = 2;

    private static final ExecutorService IO = Executors.newSingleThreadExecutor();
    private static final Handler MAIN = new Handler(Looper.getMainLooper());
    private static final int MAX_HISTORY = 200;

    static final Collator COLLATOR = Collator.getInstance(new Locale("es"));
    static { COLLATOR.setStrength(Collator.PRIMARY); }

    private static List<Track> tracks = Collections.emptyList();
    private static Map<String, Track> byUri = Collections.emptyMap();
    private static boolean loaded, loading;

    private Library() {}

    private static final java.util.regex.Pattern MARKS = java.util.regex.Pattern.compile("\\p{M}+");

    /** Minúsculas y sin tildes, para comparar al buscar. */
    public static String norm(String s) {
        if (s == null) return "";
        return MARKS.matcher(java.text.Normalizer.normalize(s.toLowerCase(), java.text.Normalizer.Form.NFD)).replaceAll("");
    }

    static SharedPreferences prefs(Context c) {
        return c.getApplicationContext().getSharedPreferences("skinplay", Context.MODE_PRIVATE);
    }

    public static String root(Context c) { return prefs(c).getString("root", null); }

    public static void setRoot(Context c, String path) { prefs(c).edit().putString("root", path).apply(); }

    public static boolean isLoaded() { return loaded; }

    public static boolean isLoading() { return loading; }

    public static List<Track> all() { return tracks; }

    public static Track get(String uri) { return uri == null ? null : byUri.get(uri); }

    /** Vuelve a leer la biblioteca en segundo plano; {@code done} corre en el hilo principal. */
    private static final List<Runnable> waiters = new ArrayList<>();

    /** Corre {@code r} (en el hilo principal) cuando la biblioteca esté cargada; si nadie la carga, la carga. */
    public static void whenLoaded(Context ctx, Runnable r) {
        if (loaded && !loading) {
            r.run();
            return;
        }
        waiters.add(r);
        if (!loading) reload(ctx, null);
    }

    public static void reload(Context ctx, Runnable done) {
        final Context app = ctx.getApplicationContext();
        final String root = root(app);
        loading = true;
        IO.execute(() -> {
            List<Track> list;
            try {
                list = root == null ? new ArrayList<>() : scan(app, root);
            } catch (Exception e) {
                list = new ArrayList<>();
            }
            Collections.sort(list, (a, b) -> COLLATOR.compare(a.title, b.title));
            for (Track t : list) t.prepareSearch();
            Map<String, Track> map = new HashMap<>();
            for (Track t : list) map.put(t.uri, t);
            final List<Track> fl = Collections.unmodifiableList(list);
            MAIN.post(() -> {
                tracks = fl;
                byUri = map;
                loaded = true;
                loading = false;
                if (done != null) done.run();
                List<Runnable> w = new ArrayList<>(waiters);
                waiters.clear();
                for (Runnable r : w) r.run();
            });
        });
    }

    private static List<Track> scan(Context c, String root) {
        Uri base = MediaStore.Audio.Media.EXTERNAL_CONTENT_URI;
        boolean genreColumn = Build.VERSION.SDK_INT >= 30;
        List<String> proj = new ArrayList<>();
        Collections.addAll(proj, MediaStore.Audio.Media._ID, MediaStore.Audio.Media.TITLE,
                MediaStore.Audio.Media.ARTIST, MediaStore.Audio.Media.ALBUM, MediaStore.Audio.Media.ALBUM_ID,
                MediaStore.Audio.Media.DURATION, MediaStore.Audio.Media.DATE_ADDED, MediaStore.Audio.Media.DATA,
                MediaStore.Audio.Media.TRACK);
        if (genreColumn) proj.add(MediaStore.Audio.AudioColumns.GENRE);

        String rootSlash = root.endsWith("/") ? root : root + "/";
        List<Track> out = new ArrayList<>();
        try (Cursor cur = c.getContentResolver().query(base, proj.toArray(new String[0]),
                MediaStore.Audio.Media.DATA + " LIKE ?", new String[]{rootSlash + "%"}, null)) {
            if (cur == null) return out;
            while (cur.moveToNext()) {
                long id = cur.getLong(0);
                String path = cur.getString(7);
                if (path == null || !path.startsWith(rootSlash)) continue;
                String file = path.substring(path.lastIndexOf('/') + 1);
                String title = cur.getString(1);
                if (title != null) title = fixMojibake(title.trim());
                if (TextUtils.isEmpty(title)) {
                    int dot = file.lastIndexOf('.');
                    title = dot > 0 ? file.substring(0, dot) : file;
                }
                String artist = clean(cur.getString(2), "Artista desconocido");
                String album = clean(cur.getString(3), "Álbum desconocido");
                String parent = path.substring(0, path.lastIndexOf('/'));
                String folder = parent.length() > root.length() ? parent.substring(rootSlash.length()) : "";
                String genre = genreColumn ? clean(cur.getString(9), null) : null;
                out.add(new Track(id, ContentUris.withAppendedId(base, id).toString(), title, artist, album,
                        cur.getLong(4), cur.getLong(5), cur.getLong(6), cur.getInt(8), path, folder,
                        genre == null ? "Sin género" : genre));
            }
        }
        if (!genreColumn) fillGenresLegacy(c, out);
        return out;
    }

    /** Antes de Android 11 el género no viene en la tabla de audio: se busca en la tabla de géneros. */
    private static void fillGenresLegacy(Context c, List<Track> list) {
        Map<Long, Track> byId = new HashMap<>();
        for (Track t : list) byId.put(t.id, t);
        try (Cursor g = c.getContentResolver().query(MediaStore.Audio.Genres.EXTERNAL_CONTENT_URI,
                new String[]{MediaStore.Audio.Genres._ID, MediaStore.Audio.Genres.NAME}, null, null, null)) {
            if (g == null) return;
            while (g.moveToNext()) {
                String name = clean(g.getString(1), null);
                if (name == null) continue;
                Uri members = MediaStore.Audio.Genres.Members.getContentUri("external", g.getLong(0));
                try (Cursor m = c.getContentResolver().query(members,
                        new String[]{MediaStore.Audio.Genres.Members.AUDIO_ID}, null, null, null)) {
                    if (m == null) continue;
                    while (m.moveToNext()) {
                        Track t = byId.get(m.getLong(0));
                        if (t != null) t.genre = name;
                    }
                }
            }
        } catch (Exception ignored) {
        }
    }

    /**
     * Etiquetas UTF-8 leídas como Latin-1 ("ArcÃ¡ngel" → "Arcángel"): si todos los caracteres caben
     * en un byte y esos bytes son UTF-8 válido, se vuelven a decodificar.
     */
    static String fixMojibake(String s) {
        boolean suspicious = false;
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            if (c > 0xFF) return s;
            if (c == 0xC3 || c == 0xC2 || c == 0xC5 || c == 0xE2) suspicious = true;
        }
        if (!suspicious) return s;
        try {
            return java.nio.charset.StandardCharsets.UTF_8.newDecoder()
                    .onMalformedInput(java.nio.charset.CodingErrorAction.REPORT)
                    .onUnmappableCharacter(java.nio.charset.CodingErrorAction.REPORT)
                    .decode(java.nio.ByteBuffer.wrap(s.getBytes(java.nio.charset.StandardCharsets.ISO_8859_1)))
                    .toString();
        } catch (java.nio.charset.CharacterCodingException e) {
            return s;
        }
    }

    private static String clean(String s, String def) {
        if (s == null) return def;
        s = fixMojibake(s.trim());
        if (s.isEmpty() || s.equals("<unknown>")) return def;
        return s;
    }

    /** Agrupa por artista, género o carpeta, con las claves en orden alfabético. */
    public static TreeMap<String, List<Track>> group(Context c, int kind) {
        TreeMap<String, List<Track>> map = new TreeMap<>(COLLATOR);
        String rootName = folderLabel(c, "");
        for (Track t : tracks) {
            String key = kind == ARTIST ? t.artist : kind == GENRE ? t.genre : folderLabel(rootName, t.folder);
            List<Track> l = map.get(key);
            if (l == null) map.put(key, l = new ArrayList<>());
            l.add(t);
        }
        Comparator<Track> order = kind == FOLDER
                ? (a, b) -> COLLATOR.compare(a.fileName(), b.fileName())
                : (a, b) -> {
                    int r = COLLATOR.compare(a.album, b.album);
                    if (r != 0) return r;
                    r = Integer.compare(a.trackNo, b.trackNo);
                    return r != 0 ? r : COLLATOR.compare(a.title, b.title);
                };
        for (List<Track> l : map.values()) Collections.sort(l, order);
        return map;
    }

    private static String folderLabel(String rootName, String folder) {
        return folder.isEmpty() ? rootName : folder;
    }

    public static String folderLabel(Context c, String folder) {
        if (!folder.isEmpty()) return folder;
        String r = root(c);
        return r == null ? "Música" : new File(r).getName();
    }

    public static List<Track> recentlyAdded(int max) {
        List<Track> l = new ArrayList<>(tracks);
        Collections.sort(l, (a, b) -> Long.compare(b.dateAdded, a.dateAdded));
        return l.size() > max ? new ArrayList<>(l.subList(0, max)) : l;
    }

    // ---- Historial (lo escribe el servicio de reproducción) ----

    public static synchronized void addHistory(Context c, String uri) {
        if (TextUtils.isEmpty(uri)) return;
        SharedPreferences p = prefs(c);
        List<String> h = new ArrayList<>();
        h.add(uri);
        for (String s : p.getString("history", "").split("\n")) {
            if (!s.isEmpty() && !s.equals(uri) && h.size() < MAX_HISTORY) h.add(s);
        }
        p.edit().putString("history", TextUtils.join("\n", h)).apply();
    }

    // ------------------------------------------------------------------ favoritos

    /** Avisos (hilo principal) cuando cambian los favoritos, para el corazón de la app y del auto. */
    public static final List<Runnable> favoriteListeners = new ArrayList<>();
    private static java.util.LinkedHashSet<String> favs;

    private static java.util.LinkedHashSet<String> favs(Context c) {
        if (favs == null) {
            favs = new java.util.LinkedHashSet<>();
            for (String s : prefs(c).getString("favorites", "").split("\n")) if (!s.isEmpty()) favs.add(s);
        }
        return favs;
    }

    public static synchronized boolean isFavorite(Context c, String uri) {
        return uri != null && favs(c).contains(uri);
    }

    /** Marca o desmarca; devuelve el estado nuevo. */
    public static synchronized boolean toggleFavorite(Context c, String uri) {
        if (TextUtils.isEmpty(uri)) return false;
        java.util.LinkedHashSet<String> f = favs(c);
        boolean on;
        if (f.remove(uri)) {
            on = false;
        } else {
            // las nuevas primero
            java.util.LinkedHashSet<String> n = new java.util.LinkedHashSet<>();
            n.add(uri);
            n.addAll(f);
            favs = f = n;
            on = true;
        }
        prefs(c).edit().putString("favorites", TextUtils.join("\n", f)).apply();
        MAIN.post(() -> {
            for (Runnable r : new ArrayList<>(favoriteListeners)) r.run();
        });
        return on;
    }

    /** Favoritos, la última marcada primero. */
    public static synchronized List<Track> favorites(Context c) {
        List<Track> out = new ArrayList<>();
        for (String s : favs(c)) {
            Track t = byUri.get(s);
            if (t != null) out.add(t);
        }
        return out;
    }

    public static List<Track> recentlyPlayed(Context c) {
        List<Track> out = new ArrayList<>();
        for (String s : prefs(c).getString("history", "").split("\n")) {
            Track t = byUri.get(s);
            if (t != null) out.add(t);
        }
        return out;
    }
}
