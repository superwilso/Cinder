"""Build a disposable player map from cinder-db's three-song test library."""

import shutil
import sqlite3
import sys
from pathlib import Path

root = Path(sys.argv[1]) / "fs"
db = root / "db"
state = root / "data" / "cinder"
db.mkdir(parents=True)
state.mkdir(parents=True)
schema = Path(__file__).resolve().parents[2] / "player/cinder-db/tests/library.sql"
with sqlite3.connect(db / "MTPDB.dat") as library:
    library.executescript(schema.read_text(encoding="utf-8"))
# This map represents a returning listener with an unchanged library. Preserve mtime
# as well as size so the shell recognises its last good copy. Otherwise a real fsync
# during boot can outlast the virtual clock's first Bluetooth reconnect and row taps.
shutil.copy2(db / "MTPDB.dat", db / "MTPDB.cinder-good")
# Deliberately out of title and database order, starting on the second track.
(state / "queue.conf").write_text("ctx=2,3,1\nidx=1\n")
(state / "resume.conf").write_text("track=3\npos=9000\n")
