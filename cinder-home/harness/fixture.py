"""Build a disposable player map from cinder-db's three-song test library."""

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
# Deliberately out of title and database order, starting on the second track.
(state / "queue.conf").write_text("ctx=2,3,1\nidx=1\n")
(state / "resume.conf").write_text("track=3\npos=9000\n")
