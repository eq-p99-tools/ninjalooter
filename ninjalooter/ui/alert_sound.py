import os

from PySide6.QtCore import QObject, QUrl
from PySide6.QtMultimedia import QAudioOutput, QMediaDevices, QMediaPlayer

from ninjalooter import logger

LOG = logger.getLogger(__name__)

# Two reused players let a second cue overlap the first. Creating a new
# QAudioOutput for every alert leaks a Windows audio client: EndOfMedia is not
# reliable, so those clients were never released and sound died after the app
# had been open for days.
_MAX_CUES = 2


class _Cue:
    def __init__(self, owner: QObject):
        self.player = QMediaPlayer(owner)
        self.audio = None
        self.busy = False
        self.started = 0.0
        self._heard_playback = False
        self._replacing = False
        self.replace_output()
        self.player.playbackStateChanged.connect(self._on_state)
        self.player.errorOccurred.connect(self._on_error)

    def replace_output(self) -> None:
        self._replacing = True
        try:
            previous = self.audio
            self.audio = QAudioOutput(self.player)
            self.audio.setVolume(1.0)
            self.player.setAudioOutput(self.audio)
            if previous is not None:
                previous.deleteLater()
        finally:
            self._replacing = False

    def start(self, path: str, started: float) -> None:
        self.busy = True
        self.started = started
        self._heard_playback = False
        self.player.stop()
        self.player.setSource(QUrl.fromLocalFile(path))
        self.player.play()

    def _on_state(self, state) -> None:
        playing = QMediaPlayer.PlaybackState.PlayingState
        stopped = QMediaPlayer.PlaybackState.StoppedState
        if state == playing:
            self._heard_playback = True
        elif state == stopped and self._heard_playback:
            self._heard_playback = False
            self.busy = False

    def _on_error(self, error, message: str) -> None:
        if error == QMediaPlayer.Error.NoError or self._replacing:
            return
        LOG.error("Couldn't play soundfile: %s", message)
        self._heard_playback = False
        self.busy = False
        self.replace_output()


class AlertSoundPlayer(QObject):
    """Plays alert sounds on the UI thread."""

    def __init__(self, parent=None):
        super().__init__(parent)
        self._cues = []
        self._next_start = 0
        self._devices = QMediaDevices(self)
        self._devices.audioOutputsChanged.connect(self._refresh_outputs)

    def play(self, soundfile: str) -> None:
        path = os.path.abspath(os.fspath(soundfile))
        if not os.path.isfile(path):
            LOG.error("Couldn't play soundfile, missing: %s", path)
            return
        try:
            cue = self._cue_for_next_play()
            self._next_start += 1
            cue.start(path, self._next_start)
        except Exception:
            LOG.exception("Couldn't play soundfile.")

    def _cue_for_next_play(self) -> _Cue:
        for cue in self._cues:
            if not cue.busy:
                return cue
        if len(self._cues) < _MAX_CUES:
            cue = _Cue(self)
            self._cues.append(cue)
            return cue
        cue = min(self._cues, key=lambda item: item.started)
        LOG.info("Reusing an alert player that had not finished")
        return cue

    def _refresh_outputs(self) -> None:
        for cue in self._cues:
            cue.replace_output()
