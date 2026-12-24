package com.skinplay;

import android.app.PendingIntent;
import android.content.Context;
import android.content.Intent;
import android.media.audiofx.AudioEffect;
import android.net.Uri;

import androidx.annotation.Nullable;
import androidx.media3.common.AudioAttributes;
import androidx.media3.common.C;
import androidx.media3.common.MediaItem;
import androidx.media3.common.Player;
import androidx.media3.common.audio.AudioProcessor;
import androidx.media3.exoplayer.DefaultRenderersFactory;
import androidx.media3.exoplayer.ExoPlayer;
import androidx.media3.exoplayer.audio.AudioSink;
import androidx.media3.exoplayer.audio.DefaultAudioSink;
import androidx.media3.exoplayer.audio.TeeAudioProcessor;
import androidx.media3.session.MediaSession;
import androidx.media3.session.MediaLibraryService;



/**
 * Reproduce en segundo plano, con notificación y controles en la pantalla de bloqueo. También expone la
 * biblioteca (pestañas, búsqueda) a Android Auto y otros navegadores de medios: ver {@link AutoLibrary}.
 */
public class PlaybackService extends MediaLibraryService {
    /** Sesión de audio del reproductor, para abrir el ecualizador del sistema. */
    static volatile int audioSessionId = C.AUDIO_SESSION_ID_UNSET;

    private MediaLibrarySession session;

    /** La pista como elemento del reproductor (mediaId = uri, que es lo que usan la lista y el historial). */
    static MediaItem toItem(Track t) {
        return new MediaItem.Builder()
                .setMediaId(t.uri)
                .setUri(t.uri)
                .setMediaMetadata(new androidx.media3.common.MediaMetadata.Builder()
                        .setTitle(t.title)
                        .setArtist(t.artist)
                        .setAlbumTitle(t.album)
                        .setGenre(t.genre)
                        .setIsBrowsable(false)
                        .setIsPlayable(true)
                        .setArtworkUri(Uri.parse("content://media/external/audio/albumart/" + t.albumId))
                        .build())
                .build();
    }

    @Override
    public void onCreate() {
        super.onCreate();
        EqProcessor.load(this);
        // Salida de audio con una "derivación" que copia el PCM para el visualizador (sin micrófono)
        DefaultRenderersFactory renderers = new DefaultRenderersFactory(this) {
            @Override
            protected AudioSink buildAudioSink(Context context, boolean enableFloatOutput,
                                               boolean enableAudioTrackPlaybackParams) {
                return new DefaultAudioSink.Builder(context)
                        .setEnableFloatOutput(enableFloatOutput)
                        .setEnableAudioTrackPlaybackParams(enableAudioTrackPlaybackParams)
                        .setAudioProcessors(new AudioProcessor[]{
                                new TeeAudioProcessor(AnaTap.INSTANCE),   // analizador: el audio tal cual, sin EQ
                                new EqProcessor(),                        // EQ, preamp y balance
                                new TeeAudioProcessor(VisTap.INSTANCE)})  // el visualizador ve el audio ya ecualizado
                        .build();
            }
        };
        ExoPlayer player = new ExoPlayer.Builder(this, renderers)
                .setAudioAttributes(new AudioAttributes.Builder()
                        .setUsage(C.USAGE_MEDIA).setContentType(C.AUDIO_CONTENT_TYPE_MUSIC).build(), true)
                .setHandleAudioBecomingNoisy(true)
                .setWakeMode(C.WAKE_MODE_LOCAL)
                .build();
        audioSessionId = player.getAudioSessionId();
        Intent fx = new Intent(AudioEffect.ACTION_OPEN_AUDIO_EFFECT_CONTROL_SESSION)
                .putExtra(AudioEffect.EXTRA_AUDIO_SESSION, audioSessionId)
                .putExtra(AudioEffect.EXTRA_PACKAGE_NAME, getPackageName())
                .putExtra(AudioEffect.EXTRA_CONTENT_TYPE, AudioEffect.CONTENT_TYPE_MUSIC);
        sendBroadcast(fx);

        player.addListener(new Player.Listener() {
            @Override
            public void onMediaItemTransition(@Nullable MediaItem item, int reason) {
                if (item != null) Library.addHistory(PlaybackService.this, item.mediaId);
                QueueStore.savePosition(PlaybackService.this, player);
                if (item == null || !item.mediaId.equals(abItem)) abClear(); // otra canción: sin A-B
                updateButtons();
            }

            @Override
            public void onPlaybackStateChanged(int state) {
                if (state == Player.STATE_READY) skipped = 0;
            }

            /** El archivo ya no existe (lo borraron por fuera): sigue con la siguiente. */
            @Override
            public void onPlayerError(androidx.media3.common.PlaybackException e) {
                if (e.errorCode != androidx.media3.common.PlaybackException.ERROR_CODE_IO_FILE_NOT_FOUND) return;
                MediaItem cur = player.getCurrentMediaItem();
                Track t = cur == null ? null : Library.get(cur.mediaId);
                if (t != null && !new java.io.File(t.path).exists())
                    Library.rescan(PlaybackService.this, t.path, null); // que Android la quite de su índice
                // el tope evita dar vueltas sin fin si faltan todas (p. ej. sin la tarjeta SD)
                if (!player.hasNextMediaItem() || ++skipped >= Math.min(500, player.getMediaItemCount())) return;
                player.seekToNextMediaItem();
                player.prepare();
            }

            @Override
            public void onTimelineChanged(androidx.media3.common.Timeline timeline, int reason) {
                if (reason == Player.TIMELINE_CHANGE_REASON_PLAYLIST_CHANGED && !restoring)
                    QueueStore.saveQueue(PlaybackService.this, player);
            }

            @Override
            public void onIsPlayingChanged(boolean playing) {
                QueueStore.savePosition(PlaybackService.this, player);
                handler.removeCallbacks(savePos);
                if (playing) handler.postDelayed(savePos, 10_000);
            }

            @Override
            public void onShuffleModeEnabledChanged(boolean on) {
                updateButtons();
                QueueStore.savePosition(PlaybackService.this, player);
            }

            @Override
            public void onRepeatModeChanged(int mode) {
                QueueStore.savePosition(PlaybackService.this, player);
            }
        });
        this.player = player;
        restoreQueue();

        PendingIntent open = PendingIntent.getActivity(this, 0,
                new Intent(this, MainActivity.class).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
                PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);

        auto = new AutoLibrary(this);
        session = new MediaLibrarySession.Builder(this, player, auto)
                .setSessionActivity(open)
                .build();
        instance = this;
        Library.favoriteListeners.add(favChanged);
        Library.changeListeners.add(libChanged);
        updateButtons();
    }

    private ExoPlayer player;
    private boolean restoring;
    private int skipped; // canciones seguidas saltadas porque su archivo no existe

    /** El servicio vivo (la app corre en el mismo proceso). */
    @Nullable static PlaybackService instance;

    // ------------------------------------------------------------------ corazón y aleatorio (auto y notificación)

    static final androidx.media3.session.SessionCommand FAV =
            new androidx.media3.session.SessionCommand("com.skinplay.FAV", android.os.Bundle.EMPTY);
    static final androidx.media3.session.SessionCommand SHUFFLE =
            new androidx.media3.session.SessionCommand("com.skinplay.SHUFFLE", android.os.Bundle.EMPTY);
    private AutoLibrary auto;
    /** Música nueva o borrada: el auto vuelve a pedir las carpetas que tiene abiertas. */
    private final Runnable libChanged = () -> {
        if (session != null) auto.notifyAll(session);
    };
    private final Runnable favChanged = () -> {
        updateButtons();
        if (session != null) session.notifyChildrenChanged("favorites", Library.favorites(this).size(), null);
    };

    /** Marca o desmarca la canción que suena; devuelve el estado nuevo. */
    boolean toggleCurrentFavorite() {
        MediaItem cur = player == null ? null : player.getCurrentMediaItem();
        return cur != null && Library.toggleFavorite(this, cur.mediaId);
    }

    private void updateButtons() {
        if (session == null || player == null) return;
        MediaItem cur = player.getCurrentMediaItem();
        boolean on = cur != null && Library.isFavorite(this, cur.mediaId);
        androidx.media3.session.CommandButton b = new androidx.media3.session.CommandButton.Builder(
                on ? androidx.media3.session.CommandButton.ICON_HEART_FILLED
                        : androidx.media3.session.CommandButton.ICON_HEART_UNFILLED)
                .setDisplayName(on ? Tr.s("Quitar de favoritos", "Remove from favorites") : Tr.s("Agregar a favoritos", "Add to favorites"))
                .setSessionCommand(FAV)
                .build();
        boolean sh = player.getShuffleModeEnabled();
        androidx.media3.session.CommandButton mix = new androidx.media3.session.CommandButton.Builder(
                sh ? androidx.media3.session.CommandButton.ICON_SHUFFLE_ON
                        : androidx.media3.session.CommandButton.ICON_SHUFFLE_OFF)
                .setDisplayName(sh ? Tr.s("Desactivar aleatorio", "Turn shuffle off") : Tr.s("Activar aleatorio", "Turn shuffle on"))
                .setSessionCommand(SHUFFLE)
                .build();
        session.setMediaButtonPreferences(com.google.common.collect.ImmutableList.of(b, mix));
    }

    // ------------------------------------------------------------------ repetición A-B

    private long abA = -1, abB = -1;
    @Nullable private String abItem;
    /** Vigila la posición (cada 10 ms) y al llegar a B vuelve a A. */
    private final Runnable abTick = new Runnable() {
        @Override
        public void run() {
            if (abB < 0 || player == null) return;
            if (player.getCurrentPosition() >= abB) player.seekTo(abA);
            handler.postDelayed(this, 10);
        }
    };

    /** 0 = apagado, 1 = inicio marcado, 2 = repitiendo de A a B. */
    int abState() {
        return abB >= 0 ? 2 : abA >= 0 ? 1 : 0;
    }

    long abStart() { return abA; }

    long abEnd() { return abB; }

    /**
     * Primera vez: marca el inicio. Segunda: marca el final y repite. Tercera: borra y sigue la canción.
     * Devuelve el estado nuevo; -1 si el final quedó antes del inicio (no cambia nada).
     */
    int abPress() {
        if (player == null || player.getCurrentMediaItem() == null) return 0;
        long pos = player.getCurrentPosition();
        switch (abState()) {
            case 0:
                abA = pos;
                abItem = player.getCurrentMediaItem().mediaId;
                return 1;
            case 1:
                if (pos <= abA + 100) return -1;
                abB = pos;
                player.seekTo(abA);
                handler.removeCallbacks(abTick);
                handler.post(abTick);
                return 2;
            default:
                abClear();
                return 0;
        }
    }

    private void abClear() {
        handler.removeCallbacks(abTick);
        abA = abB = -1;
        abItem = null;
    }
    private final android.os.Handler handler = new android.os.Handler(android.os.Looper.getMainLooper());
    private final Runnable savePos = new Runnable() {
        @Override
        public void run() {
            if (player == null) return;
            QueueStore.savePosition(PlaybackService.this, player);
            if (player.isPlaying()) handler.postDelayed(this, 10_000);
        }
    };

    /** Al abrir: lo último que sonaba, cargado y en pausa (si nadie puso otra cosa mientras tanto). */
    private void restoreQueue() {
        Library.whenLoaded(this, () -> {
            if (player == null || player.getMediaItemCount() > 0) return;
            QueueStore.Saved q = QueueStore.load(this);
            if (q == null) return;
            restoring = true;
            player.setShuffleModeEnabled(q.shuffle);
            player.setRepeatMode(q.repeat);
            player.setMediaItems(q.items, q.index, q.position);
            restoring = false;
            player.setPlayWhenReady(false);
            player.prepare();
        });
    }

    @Nullable
    @Override
    public MediaLibrarySession onGetSession(MediaSession.ControllerInfo controllerInfo) {
        return session;
    }

    @Override
    public void onTaskRemoved(@Nullable Intent rootIntent) {
        Player p = session == null ? null : session.getPlayer();
        if (p != null) QueueStore.savePosition(this, p);
        if (p == null || !p.getPlayWhenReady() || p.getMediaItemCount() == 0
                || p.getPlaybackState() == Player.STATE_ENDED) {
            stopSelf();
        } else if (stopOnClose(this)) {
            // En el auto sigue sonando aunque cierren la app en el teléfono
            boolean auto = false;
            for (MediaSession.ControllerInfo c : session.getConnectedControllers())
                auto |= "com.google.android.projection.gearhead".equals(c.getPackageName());
            final boolean autoController = auto;
            new Thread(() -> {
                boolean car = inCar(autoController);
                handler.post(() -> {
                    if (!car && session != null) pauseAllPlayersAndStopSelf();
                });
            }).start();
        }
    }

    /** Ajuste del menú: quitar la app de recientes detiene la música (por defecto, sigue). */
    static boolean stopOnClose(Context c) {
        return Library.prefs(c).getBoolean("stopOnClose", false);
    }

    /** ¿Conectado a Android Auto? Es la consulta de androidx.car.app.connection.CarConnection. */
    private boolean inCar(boolean autoController) {
        try (android.database.Cursor c = getContentResolver().query(
                Uri.parse("content://androidx.car.app.connection"), new String[]{"CarConnectionState"}, null, null, null)) {
            if (c != null && c.moveToFirst()) return c.getInt(c.getColumnIndexOrThrow("CarConnectionState")) != 0;
        } catch (RuntimeException e) {
            // no contesta: se mira si Android Auto está usando la sesión
        }
        return autoController;
    }

    @Override
    public void onDestroy() {
        handler.removeCallbacks(savePos);
        Library.favoriteListeners.remove(favChanged);
        Library.changeListeners.remove(libChanged);
        abClear();
        if (instance == this) instance = null;
        if (session != null) {
            Player p = session.getPlayer();
            QueueStore.savePosition(this, p);
            Intent fx = new Intent(AudioEffect.ACTION_CLOSE_AUDIO_EFFECT_CONTROL_SESSION)
                    .putExtra(AudioEffect.EXTRA_AUDIO_SESSION, audioSessionId)
                    .putExtra(AudioEffect.EXTRA_PACKAGE_NAME, getPackageName());
            sendBroadcast(fx);
            p.release();
            session.release();
            session = null;
        }
        super.onDestroy();
    }
}
