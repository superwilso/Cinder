CREATE TABLE albums  (id INTEGER PRIMARY KEY, initial INTEGER, sort_str TEXT, search_str TEXT, value TEXT);
CREATE TABLE artists (id INTEGER PRIMARY KEY, initial INTEGER, sort_str TEXT, search_str TEXT, value TEXT, imagefile TEXT, face_x INTEGER, face_y INTEGER, face_w INTEGER, face_h INTEGER);
-- ALBUM ARTISTS ARE A SEPARATE TABLE WITH ITS OWN ID SPACE. On the real device it has
-- 180 rows against `artists`' 272, so the two agree only up to the first artist that
-- never appears as an album artist and diverge from there. Modelling it as a distinct
-- table is the whole point of this fixture row — see the test below.
CREATE TABLE albumartists (id INTEGER PRIMARY KEY, initial INTEGER, sort_str TEXT, search_str TEXT, value TEXT);
CREATE TABLE schema  (prop_type INTEGER, akey INTEGER, data_type INTEGER, prop_name TEXT, PRIMARY KEY(prop_type,akey));
CREATE TABLE object_ext_int (object_id INTEGER, akey INTEGER, value INTEGER DEFAULT 0, PRIMARY KEY(object_id,akey));
CREATE TABLE images  (id INTEGER PRIMARY KEY, dataform INTEGER, dataoffset INTEGER, datasize INTEGER, value TEXT, digest TEXT, bmpfile TEXT, bmpwidth INTEGER, bmpheight INTEGER);
CREATE TABLE releaseyears (id INTEGER PRIMARY KEY, initial INTEGER, sort_str TEXT, search_str TEXT, value TEXT);
CREATE TABLE genres (id INTEGER PRIMARY KEY, initial INTEGER, sort_str TEXT, value TEXT);
CREATE TABLE object_body (
    object_id INTEGER PRIMARY KEY AUTOINCREMENT, object_type INTEGER NOT NULL,
    parent_id INTEGER, reference_id INTEGER,
    child_index INTEGER, media_type INTEGER DEFAULT 0, format INTEGER DEFAULT 0,
    initial INTEGER, sort_str TEXT, search_str TEXT, title TEXT DEFAULT "",
    addedtime INTEGER DEFAULT 0, filename TEXT, filesize INTEGER, albumartist_id INTEGER,
    series_no INTEGER, disc_no INTEGER, is_high_resolution INTEGER,
    album_id INTEGER, artist_id INTEGER, releaseyear_id INTEGER, genre_id INTEGER,
    othumb_id INTEGER, mthumb_id INTEGER);
INSERT INTO albums  VALUES (10,0,'last smoke','last smoke','Last Smoke Before the Snowstorm');
INSERT INTO albums  VALUES (11,0,'harvest','harvest','Harvest Moon');
-- Orphan lookup row: the stock scanner leaves these behind when the music is deleted,
-- and they used to surface in the UI as real albums with "0 songs".
INSERT INTO albums  VALUES (12,0,'ghost','ghost','Deleted Album');
INSERT INTO artists VALUES (20,0,'leftwich','leftwich','Benjamin Francis Leftwich',NULL,0,0,0,0);
INSERT INTO artists VALUES (21,0,'cold','cold','Cold Stone & Sea',NULL,0,0,0,0);
-- The SAME ids carry DIFFERENT names in `albumartists` — which is exactly the shape of
-- the real DB, and exactly what makes joining albumartist_id against `artists` produce
-- a wrong-but-plausible name instead of an obvious failure.
INSERT INTO albumartists VALUES (20,0,'leftwich','leftwich','Benjamin Francis Leftwich');
INSERT INTO albumartists VALUES (21,0,'someone','someone','Someone Else Entirely');
INSERT INTO schema  VALUES (1,7,2,'DURATION');
INSERT INTO images  VALUES (100,0,4096,20000,'/music/atlas.flac','d1','/db/thumb/100.bmp',92,92);
INSERT INTO genres VALUES (1,0,'','');
INSERT INTO genres VALUES (2,82,'ROCK','Rock');
INSERT INTO releaseyears VALUES (30,0,'2012','2012','2012');
INSERT INTO releaseyears VALUES (31,0,'1992','1992','1992');
-- THE FILE TREE, exactly as the device stores it. `filename` is a BARE BASENAME and the
-- directories are separate rows linked by parent_id; the storage ROOTS (parent_id 0)
-- select the mount. Modelling this correctly is not decoration — the old fixture put
-- absolute paths in `filename`, which no real DB does, and that is precisely why the
-- "hand PlayerService a path with no directory" bug survived every test until 07-28.
-- BOTH storages are represented: this device keeps roughly a third of the library on
-- the microSD, under a separate root.
INSERT INTO object_body (object_id,object_type,parent_id,media_type,title,filename) VALUES (900,1,0,0,'internal','internal');
INSERT INTO object_body (object_id,object_type,parent_id,media_type,title,filename) VALUES (901,1,900,0,'MUSIC','MUSIC');
INSERT INTO object_body (object_id,object_type,parent_id,media_type,title,filename) VALUES (902,1,901,0,'Benjamin Francis Leftwich - Last Smoke','Benjamin Francis Leftwich - Last Smoke');
INSERT INTO object_body (object_id,object_type,parent_id,media_type,title,filename) VALUES (910,1,0,0,'external','external');
INSERT INTO object_body (object_id,object_type,parent_id,media_type,title,filename) VALUES (911,1,910,0,'MUSIC','MUSIC');
INSERT INTO object_body (object_id,object_type,parent_id,media_type,title,filename) VALUES (912,1,911,0,'Neil Young - Harvest Moon','Neil Young - Harvest Moon');
-- An unrecognised root: tracks under it must degrade to the bare basename, not guess.
INSERT INTO object_body (object_id,object_type,parent_id,media_type,title,filename) VALUES (920,1,0,0,'limited','limited');
INSERT INTO object_body (object_id,object_type,parent_id,media_type,title,filename) VALUES (921,1,920,0,'ODD','ODD');
INSERT INTO object_body (object_id,object_type,parent_id,media_type,child_index,title,filename,series_no,disc_no,is_high_resolution,album_id,artist_id,releaseyear_id,othumb_id,addedtime)
  VALUES (1,1,902,1,0,'Atlas Hands','atlas.flac',1,1,1,10,20,30,100,5000);
UPDATE object_body SET albumartist_id=20 WHERE object_id=1;
INSERT INTO object_body (object_id,object_type,parent_id,media_type,child_index,title,filename,series_no,disc_no,is_high_resolution,album_id,artist_id,releaseyear_id,othumb_id,addedtime)
  VALUES (2,1,902,1,1,'Box of Stones','box.flac',2,1,1,10,20,30,NULL,5001);
-- A GUEST on the same album: its TRACK artist differs, but its ALBUM artist does not.
-- Grouping by track artist is what split compilations into one-track albums.
UPDATE object_body SET artist_id=21, albumartist_id=20 WHERE object_id=2;
-- On the SD CARD, and deliberately sharing a basename with the internal track below it
-- would be ambiguous — the now-playing lookup must disambiguate on the FULL path.
INSERT INTO object_body (object_id,object_type,parent_id,media_type,child_index,title,filename,series_no,disc_no,is_high_resolution,album_id,artist_id,releaseyear_id,othumb_id,addedtime)
  VALUES (3,1,912,1,0,'Harvest Moon','harvest.flac',1,1,0,11,21,31,NULL,4000);
-- Same id (21) in BOTH lookup tables, different names: the album artist must come from
-- `albumartists` ("Someone Else Entirely"), never from `artists` ("Cold Stone & Sea").
UPDATE object_body SET albumartist_id=21 WHERE object_id=3;
-- a folder (media_type 0) and a stray cover image (media_type 3) — both must be excluded
INSERT INTO object_body (object_id,object_type,media_type,title,filename,album_id) VALUES (9,0,0,'A Folder',NULL,NULL);
INSERT INTO object_body (object_id,object_type,media_type,child_index,title,filename,album_id) VALUES (8,2,3,0,'Cover','Cover.jpg',10);
-- A playlist: a container (type 1) whose children are type-3 entries pointing at
-- tracks by reference_id, ordered by child_index (NOT title order).
INSERT INTO object_body (object_id,object_type,parent_id,media_type,title,filename) VALUES (50,1,0,0,'Night Bus',NULL);
INSERT INTO object_body (object_id,object_type,parent_id,reference_id,child_index) VALUES (51,3,50,3,0);
INSERT INTO object_body (object_id,object_type,parent_id,reference_id,child_index) VALUES (52,3,50,1,1);
-- Orphan entry: its parent playlist was deleted. Must NOT produce a ghost playlist
-- (3028 of 3151 entries were orphans on the real device DB).
INSERT INTO object_body (object_id,object_type,parent_id,reference_id,child_index) VALUES (53,3,999,2,0);
INSERT INTO object_ext_int VALUES (1,7,272000);
INSERT INTO object_ext_int VALUES (3,7,303000);
-- SENSME, exactly as the stock scanner writes it after a PC tool tagged the file
-- (RE_sensme_musiccenter.md §9/§10). Track 1 carries a Flint-shaped row set: the
-- bitmask, the five axes, the sabi, and SMFMF12TONEV1 written as 0. Track 3 carries a
-- Music Center-shaped one: the same properties PLUS the ones its bigger tag fills in.
-- Track 2 was never analysed and must not appear in the map at all.
INSERT INTO schema VALUES (1,50,119,'WMCHANNELINFO');
INSERT INTO schema VALUES (1,51,73,'SENSMECHANNELID');
INSERT INTO schema VALUES (1,52,2,'SENSMETEMPO');
INSERT INTO schema VALUES (1,53,2,'SENSMEMOOD');
INSERT INTO schema VALUES (1,54,2,'SENSMETYPE');
INSERT INTO schema VALUES (1,55,2,'SENSMESTYLE');
INSERT INTO schema VALUES (1,56,2,'SENSMETIME');
INSERT INTO schema VALUES (1,57,2,'SMFMF12TONEV1');
INSERT INTO schema VALUES (1,60,119,'SABI');
-- track 1: channels 515 = bits 0,1,9 -> ids 0 and 8 (Active + Morning)
INSERT INTO object_ext_int VALUES (1,50,515);
INSERT INTO object_ext_int VALUES (1,52,131);
INSERT INTO object_ext_int VALUES (1,53,89);
INSERT INTO object_ext_int VALUES (1,54,26);
INSERT INTO object_ext_int VALUES (1,55,64);
INSERT INTO object_ext_int VALUES (1,56,24);
INSERT INTO object_ext_int VALUES (1,57,0);
INSERT INTO object_ext_int VALUES (1,60,75763);
-- track 3: channels 4101 = bits 0,2,12 -> ids 1 and 11 (Emotional + Night)
INSERT INTO object_ext_int VALUES (3,50,4101);
INSERT INTO object_ext_int VALUES (3,51,1);
INSERT INTO object_ext_int VALUES (3,52,91);
INSERT INTO object_ext_int VALUES (3,53,41);
INSERT INTO object_ext_int VALUES (3,54,82);
INSERT INTO object_ext_int VALUES (3,55,52);
INSERT INTO object_ext_int VALUES (3,56,65);
INSERT INTO object_ext_int VALUES (3,57,0);
INSERT INTO object_ext_int VALUES (3,60,2429);
