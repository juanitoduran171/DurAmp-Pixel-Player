package com.skinplay;

import android.content.Context;
import android.net.Uri;
import android.os.Bundle;

import androidx.annotation.Nullable;
import androidx.media3.common.MediaItem;
import androidx.media3.common.MediaMetadata;
import androidx.media3.common.Player;
import androidx.media3.session.LibraryResult;
import androidx.media3.session.MediaConstants;
import androidx.media3.session.MediaLibraryService.LibraryParams;
import androidx.media3.session.MediaLibraryService.MediaLibrarySession;
import androidx.media3.session.MediaSession;

import com.google.common.collect.ImmutableList;
import com.google.common.util.concurrent.Futures;
import com.google.common.util.concurrent.ListenableFuture;
import com.google.common.util.concurrent.SettableFuture;

import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;

/**
 * La biblioteca vista desde fuera de la app (Android Auto y otros "navegadores de medios"):
 * las mismas pestañas que en el teléfono, búsqueda y reproducción por voz.
 *
 * <p>Identificadores: carpetas = "artists", "artist/Nombre", "genre/…", "folder/…", "tracks", "recent",
 * "added", "queue", "more"; canciones = "&lt;carpeta&gt;|&lt;uri&gt;" (así se sabe con qué lista sonar);
 * "play|&lt;carpeta&gt;" y "shuffle|&lt;carpeta&gt;" reproducen la carpeta entera.
 */
final class AutoLibrary implements MediaLibrarySession.Callback {

    static final String ROOT = "root";
    private static final int MAX_ADDED = 300, MAX_SEARCH = 100;

    private final Context ctx;

    AutoLibrary(Context ctx) {
        this.ctx = ctx.getApplicationContext();
    }

    // ------------------------------------------------------------------ elementos

    private static MediaItem folder(String id, String title, @Nullable String subtitle, int type) {
        return new MediaItem.Builder()
                .setMediaId(id)
                .setMediaMetadata(new MediaMetadata.Builder()
                        .setTitle(title)
                        .setSubtitle(subtitle)
                        .setIsBrowsable(true)
                        .setIsPlayable(false)
                        .setMediaType(type)
                        .build())
                .build();
    }

    private static MediaItem action(String id, String title, String subtitle) {
        return new MediaItem.Builder()
                .setMediaId(id)
                .setMediaMetadata(new MediaMetadata.Builder()
                        .setTitle(title)
                        .setSubtitle(subtitle)
                        .setIsBrowsable(false)
                        .setIsPlayable(true)
                        .setMediaType(MediaMetadata.MEDIA_TYPE_PLAYLIST)
                        .build())
                .build();
    }

    private static MediaItem song(String parent, Track t, @Nullable Bundle extras) {
        MediaItem base = PlaybackService.toItem(t);
        return base.buildUpon()
                .setMediaId(parent + "|" + t.uri)
                .setUri((Uri) null)
                .setMediaMetadata(base.mediaMetadata.buildUpon()
                        .setSubtitle(t.artist)
                        .setIsBrowsable(false)
                        .setIsPlayable(true)
                        .setMediaType(MediaMetadata.MEDIA_TYPE_MUSIC)
                        .setExtras(extras)
                        .build())
                .build();
    }

    private static String count(int n) {
        return Tr.tracks(n);
    }

    // ------------------------------------------------------------------ corazón (favoritos)

    @Override
    public MediaSession.ConnectionResult onConnect(MediaSession session, MediaSession.ControllerInfo controller) {
        androidx.media3.session.SessionCommands cmds = MediaSession.ConnectionResult.DEFAULT_SESSION_AND_LIBRARY_COMMANDS
                .buildUpon().add(PlaybackService.FAV).add(PlaybackService.SHUFFLE).build();
        return new MediaSession.ConnectionResult.AcceptedResultBuilder(session)
                .setAvailableSessionCommands(cmds)
                .build();
    }

    @Override
    public ListenableFuture<androidx.media3.session.SessionResult> onCustomCommand(
            MediaSession session, MediaSession.ControllerInfo controller,
            androidx.media3.session.SessionCommand command, Bundle args) {
        if (PlaybackService.SHUFFLE.customAction.equals(command.customAction)) {
            Player p = session.getPlayer();
            p.setShuffleModeEnabled(!p.getShuffleModeEnabled());
            return Futures.immediateFuture(new androidx.media3.session.SessionResult(androidx.media3.session.SessionResult.RESULT_SUCCESS));
        }
        if (PlaybackService.FAV.customAction.equals(command.customAction)) {
            MediaItem cur = session.getPlayer().getCurrentMediaItem();
            if (cur != null) Library.toggleFavorite(ctx, cur.mediaId);
            return Futures.immediateFuture(new androidx.media3.session.SessionResult(androidx.media3.session.SessionResult.RESULT_SUCCESS));
        }
        return Futures.immediateFuture(new androidx.media3.session.SessionResult(androidx.media3.session.SessionError.ERROR_NOT_SUPPORTED));
    }

    // ------------------------------------------------------------------ raíz y carpetas

    @Override
    public ListenableFuture<LibraryResult<MediaItem>> onGetLibraryRoot(
            MediaLibrarySession session, MediaSession.ControllerInfo browser, @Nullable LibraryParams params) {
        Bundle extras = new Bundle();
        extras.putInt(MediaConstants.EXTRAS_KEY_CONTENT_STYLE_BROWSABLE, MediaConstants.EXTRAS_VALUE_CONTENT_STYLE_LIST_ITEM);
        extras.putInt(MediaConstants.EXTRAS_KEY_CONTENT_STYLE_PLAYABLE, MediaConstants.EXTRAS_VALUE_CONTENT_STYLE_LIST_ITEM);
        extras.putBoolean("android.media.browse.SEARCH_SUPPORTED", true);
        Library.check(ctx); // música que entró o salió mientras tanto
        rootParams = params; // trae el límite de pestañas de quien pregunta
        LibraryParams out = new LibraryParams.Builder().setExtras(extras).build();
        MediaItem root = folder(ROOT, "DurAmp", null, MediaMetadata.MEDIA_TYPE_FOLDER_MIXED);
        return Futures.immediateFuture(LibraryResult.ofItem(root, out));
    }

    // Carpetas a las que alguien se suscribió, para avisar cuando cambia la biblioteca
    private final java.util.Set<String> subscribed = new java.util.HashSet<>();

    @Override
    public ListenableFuture<LibraryResult<Void>> onSubscribe(MediaLibrarySession session,
            MediaSession.ControllerInfo browser, String parentId, @Nullable LibraryParams params) {
        subscribed.add(parentId);
        return MediaLibrarySession.Callback.super.onSubscribe(session, browser, parentId, params);
    }

    /** Las carpetas suscritas cambiaron (Media3 avisa solo a quien siga suscrito a cada una). */
    void notifyAll(MediaLibrarySession session) {
        subscribed.removeIf(id -> session.getSubscribedControllers(id).isEmpty());
        for (String id : new ArrayList<>(subscribed)) session.notifyChildrenChanged(id, Integer.MAX_VALUE, null);
    }

    /** Cuántas pestañas acepta quien pregunta (Android Auto suele aceptar 4); 0 = sin límite. */
    private static int rootLimit(@Nullable LibraryParams params) {
        if (params == null) return 0;
        return params.extras.getInt(MediaConstants.EXTRAS_KEY_ROOT_CHILDREN_LIMIT, 0);
    }

    private List<MediaItem> rootChildren(@Nullable LibraryParams params) {
        List<MediaItem> all = new ArrayList<>();
        all.add(folder("artists", Tr.s("Artistas", "Artists"), null, MediaMetadata.MEDIA_TYPE_FOLDER_ARTISTS));
        // en el auto (4 pestañas) quedan a la vista Artistas, Favoritos y Pistas; lo demás en "Más"
        all.add(folder("favorites", Tr.s("Favoritos", "Favorites"), count(Library.favorites(ctx).size()), MediaMetadata.MEDIA_TYPE_FOLDER_PLAYLISTS));
        all.add(folder("tracks", Tr.s("Pistas", "Tracks"), count(Library.all().size()), MediaMetadata.MEDIA_TYPE_FOLDER_MIXED));
        all.add(folder("genres", Tr.s("Géneros", "Genres"), null, MediaMetadata.MEDIA_TYPE_FOLDER_GENRES));
        all.add(folder("recent", Tr.s("Recientes", "Recent"), Tr.s("Reproducidas hace poco", "Recently played"), MediaMetadata.MEDIA_TYPE_FOLDER_MIXED));
        all.add(folder("added", Tr.s("Añadidos", "Added"), Tr.s("Lo último que agregaste", "Your latest additions"), MediaMetadata.MEDIA_TYPE_FOLDER_MIXED));
        all.add(folder("folders", Tr.s("Carpetas", "Folders"), null, MediaMetadata.MEDIA_TYPE_FOLDER_MIXED));
        all.add(folder("queue", Tr.s("Lista", "Playlist"), Tr.s("Lo que está sonando", "Now playing"), MediaMetadata.MEDIA_TYPE_FOLDER_PLAYLISTS));
        int limit = rootLimit(params);
        if (limit <= 0 || limit >= all.size()) return all;
        // Pocas pestañas: las principales y el resto dentro de "Más"
        List<MediaItem> out = new ArrayList<>(all.subList(0, Math.max(1, limit - 1)));
        out.add(folder("more", Tr.s("Más", "More"), null, MediaMetadata.MEDIA_TYPE_FOLDER_MIXED));
        return out;
    }

    private List<MediaItem> moreChildren(@Nullable LibraryParams rootParams) {
        List<MediaItem> all = rootChildren(null);
        int limit = rootLimit(rootParams);
        int shown = limit <= 0 ? all.size() : Math.max(1, limit - 1);
        return new ArrayList<>(all.subList(Math.min(shown, all.size()), all.size()));
    }

    private LibraryParams rootParams; // las del último que pidió la raíz (para armar "Más")

    @Override
    public ListenableFuture<LibraryResult<ImmutableList<MediaItem>>> onGetChildren(
            MediaLibrarySession session, MediaSession.ControllerInfo browser, String parentId,
            int page, int pageSize, @Nullable LibraryParams params) {
        SettableFuture<LibraryResult<ImmutableList<MediaItem>>> f = SettableFuture.create();
        Library.whenLoaded(ctx, () -> {
            try {
                List<MediaItem> items = children(session, parentId, params);
                if (items == null) {
                    f.set(LibraryResult.ofError(LibraryResult.RESULT_ERROR_BAD_VALUE));
                    return;
                }
                f.set(LibraryResult.ofItemList(page(items, page, pageSize), params));
            } catch (RuntimeException e) {
                f.set(LibraryResult.ofError(LibraryResult.RESULT_ERROR_UNKNOWN));
            }
        });
        return f;
    }

    private static <T> List<T> page(List<T> l, int page, int size) {
        if (size <= 0 || size == Integer.MAX_VALUE) return l;
        int from = (int) Math.min((long) page * size, l.size());
        return l.subList(from, Math.min(l.size(), from + size));
    }

    @Nullable
    private List<MediaItem> children(MediaLibrarySession session, String id, @Nullable LibraryParams params) {
        switch (id) {
            case ROOT:
                return rootChildren(rootParams);
            case "more":
                return moreChildren(rootParams);
            case "artists":
                return groups(Library.ARTIST, "artist/", MediaMetadata.MEDIA_TYPE_ARTIST);
            case "genres":
                return groups(Library.GENRE, "genre/", MediaMetadata.MEDIA_TYPE_GENRE);
            case "folders":
                return groups(Library.FOLDER, "folder/", MediaMetadata.MEDIA_TYPE_FOLDER_MIXED);
            case "queue": {
                Player p = session.getPlayer();
                List<MediaItem> out = new ArrayList<>();
                for (int i = 0; i < p.getMediaItemCount(); i++) {
                    MediaItem mi = p.getMediaItemAt(i);
                    Track t = Library.get(mi.mediaId);
                    if (t != null) out.add(song("queue", t, null));
                }
                return out;
            }
        }
        List<Track> tracks = tracks(id);
        if (tracks == null) return null;
        List<MediaItem> out = new ArrayList<>();
        if (!tracks.isEmpty() && !id.equals("tracks")) {
            out.add(action("play|" + id, Tr.s("Reproducir todo", "Play all"), count(tracks.size())));
            if (tracks.size() > 1) out.add(action("shuffle|" + id, Tr.s("Aleatorio", "Shuffle"), count(tracks.size())));
        } else if (!tracks.isEmpty()) {
            out.add(action("shuffle|" + id, Tr.s("Aleatorio", "Shuffle"), Tr.s("Toda la biblioteca", "Whole library")));
        }
        for (Track t : tracks) out.add(song(id, t, null));
        return out;
    }

    private List<MediaItem> groups(int kind, String prefix, int type) {
        TreeMap<String, List<Track>> map = Library.group(ctx, kind);
        List<MediaItem> out = new ArrayList<>(map.size());
        for (Map.Entry<String, List<Track>> e : map.entrySet())
            out.add(folder(prefix + e.getKey(), e.getKey(), count(e.getValue().size()), type));
        return out;
    }

    /** Las canciones de una carpeta, en el orden en que se muestran; null si no existe. */
    @Nullable
    private List<Track> tracks(String id) {
        switch (id) {
            case "tracks": return Library.all();
            case "recent": return Library.recentlyPlayed(ctx);
            case "favorites": return Library.favorites(ctx);
            case "added": return Library.recentlyAdded(MAX_ADDED);
        }
        int slash = id.indexOf('/');
        if (id.startsWith("search:")) return search(id.substring(7));
        if (slash < 0) return null;
        String kind = id.substring(0, slash), key = id.substring(slash + 1);
        int k = kind.equals("artist") ? Library.ARTIST : kind.equals("genre") ? Library.GENRE
                : kind.equals("folder") ? Library.FOLDER : -1;
        if (k < 0) return null;
        List<Track> l = Library.group(ctx, k).get(key);
        return l == null ? Collections.emptyList() : l;
    }

    @Override
    public ListenableFuture<LibraryResult<MediaItem>> onGetItem(
            MediaLibrarySession session, MediaSession.ControllerInfo browser, String mediaId) {
        SettableFuture<LibraryResult<MediaItem>> f = SettableFuture.create();
        Library.whenLoaded(ctx, () -> {
            int bar = mediaId.lastIndexOf('|');
            Track t = bar >= 0 ? Library.get(mediaId.substring(bar + 1)) : null;
            if (t != null) f.set(LibraryResult.ofItem(song(mediaId.substring(0, bar), t, null), null));
            else if (mediaId.equals(ROOT)) f.set(LibraryResult.ofItem(folder(ROOT, "DurAmp", null, MediaMetadata.MEDIA_TYPE_FOLDER_MIXED), null));
            else {
                MediaItem dir = folderItem(mediaId);
                f.set(dir != null ? LibraryResult.ofItem(dir, null)
                        : LibraryResult.ofError(LibraryResult.RESULT_ERROR_BAD_VALUE));
            }
        });
        return f;
    }

    /**
     * La carpeta con ese identificador. Media3 la pide al suscribirse: si no existe rechaza la
     * suscripción y el auto no se entera de los cambios (p. ej. de Favoritos) hasta reconectar.
     */
    @Nullable
    private MediaItem folderItem(String id) {
        if (id.equals("more")) return folder("more", Tr.s("Más", "More"), null, MediaMetadata.MEDIA_TYPE_FOLDER_MIXED);
        for (MediaItem mi : rootChildren(null)) if (mi.mediaId.equals(id)) return mi;
        if (id.startsWith("search:")) return null;
        List<Track> l = tracks(id);
        return l == null || l.isEmpty() ? null
                : folder(id, id.substring(id.indexOf('/') + 1), count(l.size()), MediaMetadata.MEDIA_TYPE_FOLDER_MIXED);
    }

    // ------------------------------------------------------------------ búsqueda

    private static List<Track> search(String query) {
        String q = Library.norm(query).trim();
        List<Track> out = new ArrayList<>();
        if (q.isEmpty()) return out;
        String[] words = q.split("\\s+");
        for (Track t : Library.all()) {
            if (matches(t.nTitleArtist, words) || matches(t.nAlbumArtist, words)) {
                out.add(t);
                if (out.size() >= MAX_SEARCH) break;
            }
        }
        return out;
    }

    private static boolean matches(String text, String[] words) {
        for (String w : words) if (!text.contains(w)) return false;
        return true;
    }

    private List<MediaItem> searchItems(String query) {
        String q = Library.norm(query).trim();
        List<MediaItem> out = new ArrayList<>();
        if (q.isEmpty()) return out;
        String[] words = q.split("\\s+");
        Bundle artists = new Bundle();
        artists.putString(MediaConstants.EXTRAS_KEY_CONTENT_STYLE_GROUP_TITLE, Tr.s("Artistas", "Artists"));
        int n = 0;
        for (Map.Entry<String, List<Track>> e : Library.group(ctx, Library.ARTIST).entrySet()) {
            if (!matches(Library.norm(e.getKey()), words)) continue;
            MediaItem it = folder("artist/" + e.getKey(), e.getKey(), count(e.getValue().size()),
                    MediaMetadata.MEDIA_TYPE_ARTIST);
            out.add(it.buildUpon().setMediaMetadata(it.mediaMetadata.buildUpon().setExtras(artists).build()).build());
            if (++n >= 10) break;
        }
        Bundle songs = new Bundle();
        songs.putString(MediaConstants.EXTRAS_KEY_CONTENT_STYLE_GROUP_TITLE, Tr.s("Pistas", "Tracks"));
        for (Track t : search(query)) out.add(song("search:" + query, t, songs));
        return out;
    }

    private final Map<String, List<MediaItem>> lastSearch = new java.util.HashMap<>();

    @Override
    public ListenableFuture<LibraryResult<Void>> onSearch(
            MediaLibrarySession session, MediaSession.ControllerInfo browser, String query,
            @Nullable LibraryParams params) {
        Library.whenLoaded(ctx, () -> {
            List<MediaItem> r = searchItems(query);
            lastSearch.clear();
            lastSearch.put(query, r);
            session.notifySearchResultChanged(browser, query, r.size(), params);
        });
        return Futures.immediateFuture(LibraryResult.ofVoid());
    }

    @Override
    public ListenableFuture<LibraryResult<ImmutableList<MediaItem>>> onGetSearchResult(
            MediaLibrarySession session, MediaSession.ControllerInfo browser, String query,
            int page, int pageSize, @Nullable LibraryParams params) {
        SettableFuture<LibraryResult<ImmutableList<MediaItem>>> f = SettableFuture.create();
        Library.whenLoaded(ctx, () -> {
            List<MediaItem> r = lastSearch.get(query);
            if (r == null) r = searchItems(query);
            f.set(LibraryResult.ofItemList(page(r, page, pageSize), params));
        });
        return f;
    }

    // ------------------------------------------------------------------ reproducir

    @Override
    public ListenableFuture<List<MediaItem>> onAddMediaItems(
            MediaSession session, MediaSession.ControllerInfo controller, List<MediaItem> items) {
        // Desde la app llegan con mediaId = uri; desde Android Auto, "carpeta|uri"
        List<MediaItem> out = new ArrayList<>(items.size());
        for (MediaItem m : items) {
            String id = m.mediaId;
            int bar = id.lastIndexOf('|');
            Track t = Library.get(bar >= 0 ? id.substring(bar + 1) : id);
            if (t != null) out.add(PlaybackService.toItem(t));
            else if (m.localConfiguration != null) out.add(m);
            else if (bar < 0 && !id.isEmpty()) out.add(m.buildUpon().setUri(Uri.parse(id)).build());
        }
        return Futures.immediateFuture(out);
    }

    @Override
    public ListenableFuture<MediaSession.MediaItemsWithStartPosition> onSetMediaItems(
            MediaSession session, MediaSession.ControllerInfo controller, List<MediaItem> items,
            int startIndex, long startPositionMs) {
        boolean expand = items.size() == 1 && (items.get(0).mediaId.contains("|")
                || items.get(0).requestMetadata.searchQuery != null);
        if (!expand) {
            // La app manda la cola completa: solo se completan las URI
            return Futures.transform(onAddMediaItems(session, controller, items),
                    l -> new MediaSession.MediaItemsWithStartPosition(l, startIndex, startPositionMs),
                    com.google.common.util.concurrent.MoreExecutors.directExecutor());
        }
        SettableFuture<MediaSession.MediaItemsWithStartPosition> f = SettableFuture.create();
        MediaItem req = items.get(0);
        Library.whenLoaded(ctx, () -> f.set(expand(session, req)));
        return f;
    }

    /** Una canción tocada en una lista → toda la lista, empezando en ella; búsqueda por voz → resultados. */
    private MediaSession.MediaItemsWithStartPosition expand(MediaSession session, MediaItem req) {
        String id = req.mediaId;
        List<Track> list;
        int start = 0;
        if (id.isEmpty() || !id.contains("|")) {
            CharSequence q = req.requestMetadata.searchQuery;
            list = voiceSearch(q == null ? "" : q.toString());
        } else if (id.startsWith("play|") || id.startsWith("shuffle|")) {
            String parent = id.substring(id.indexOf('|') + 1);
            list = tracks(parent);
            if (list == null) list = new ArrayList<>();
            if (id.startsWith("shuffle|")) {
                list = new ArrayList<>(list);
                Collections.shuffle(list);
            }
        } else {
            int bar = id.lastIndexOf('|');
            String parent = id.substring(0, bar), uri = id.substring(bar + 1);
            if (parent.equals("queue")) {
                // Ya está en la cola: se deja la misma y se salta a esa canción
                Player p = session.getPlayer();
                List<MediaItem> q = new ArrayList<>();
                int at = -1;
                for (int i = 0; i < p.getMediaItemCount(); i++) {
                    MediaItem mi = p.getMediaItemAt(i);
                    if (at < 0 && mi.mediaId.equals(uri)) at = i;
                    q.add(mi);
                }
                if (at < 0) at = 0;
                return new MediaSession.MediaItemsWithStartPosition(q, at, 0);
            }
            list = tracks(parent);
            if (list == null || list.isEmpty()) {
                Track t = Library.get(uri);
                list = t == null ? new ArrayList<>() : Collections.singletonList(t);
            }
            for (int i = 0; i < list.size(); i++) if (list.get(i).uri.equals(uri)) { start = i; break; }
        }
        List<MediaItem> out = new ArrayList<>(list.size());
        for (Track t : list) out.add(PlaybackService.toItem(t));
        return new MediaSession.MediaItemsWithStartPosition(out, Math.min(start, Math.max(0, out.size() - 1)), 0);
    }

    /** "Pon X en DurAmp": artista o género exacto → todo; si no, canciones que coincidan; vacío → aleatorio. */
    private List<Track> voiceSearch(String query) {
        String q = Library.norm(query).trim();
        if (q.isEmpty()) {
            List<Track> all = new ArrayList<>(Library.all());
            Collections.shuffle(all);
            return all;
        }
        for (int kind : new int[]{Library.ARTIST, Library.GENRE}) {
            for (Map.Entry<String, List<Track>> e : Library.group(ctx, kind).entrySet())
                if (Library.norm(e.getKey()).equals(q)) return e.getValue();
        }
        return search(query);
    }

    @Override
    public ListenableFuture<MediaSession.MediaItemsWithStartPosition> onPlaybackResumption(
            MediaSession session, MediaSession.ControllerInfo controller, boolean isForPlayback) {
        // Al darle "reproducir" desde el auto sin cola: lo último que sonó
        SettableFuture<MediaSession.MediaItemsWithStartPosition> f = SettableFuture.create();
        Library.whenLoaded(ctx, () -> {
            QueueStore.Saved q = QueueStore.load(ctx); // primero, la cola que sonaba
            if (q != null) {
                f.set(new MediaSession.MediaItemsWithStartPosition(q.items, q.index, q.position));
                return;
            }
            List<MediaItem> out = new ArrayList<>();
            for (Track t : Library.recentlyPlayed(ctx)) out.add(PlaybackService.toItem(t));
            if (out.isEmpty()) for (Track t : Library.all()) out.add(PlaybackService.toItem(t));
            f.set(new MediaSession.MediaItemsWithStartPosition(out, 0, 0));
        });
        return f;
    }
}
