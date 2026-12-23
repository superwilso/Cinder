#!/usr/bin/env python3
"""fake_media_server.py — a made-up DLNA/UPnP music server to test the player's media client against.

WHY THIS EXISTS. Settings > Wi-Fi > Media servers (player/cinder-core/src/media.rs) is only ever
tried against whatever server the owner has at home. This one answers exactly what that client asks
(SSDP search, device description, ContentDirectory Browse and Search, songs, covers) and offers a
library that holds the awkward cases: a song with no length, an album with no cover, a song the
player cannot decode, a picture after an album's songs, an empty folder, a folder of 3000 songs, a
song that answers 404. Nothing on disk is read: the tones and covers are made at start, in memory.

Python standard library only; runs on Linux and on Windows Python. The player is on Wi-Fi and WSL's
network does not see its multicast, so run it with Windows Python when the player is the client.

    tools/fake_media_server.py                  serve on this PC's LAN address
    tools/fake_media_server.py --ip 192.168.1.5 --port 8200
    tools/fake_media_server.py --slow 6         every Browse answers 6 s late (a late answer)
    tools/fake_media_server.py --selftest       start on 127.0.0.1, ask it over HTTP, print OK

Each song is a 20 s WAV tone of its own pitch, so next and previous can be told apart by ear.
"""
import argparse
import html
import http.server
import io
import re
import socket
import struct
import sys
import threading
import time
import wave
import zlib

GROUP = "239.255.255.250"
UDN = "uuid:5c1f0a52-7d3e-4b8a-9a61-0c1de2a7f001"
RATE = 22050
SECONDS = 20
NS = ('xmlns:dc="http://purl.org/dc/elements/1.1/" '
      'xmlns:upnp="urn:schemas-upnp-org:metadata-1-0/upnp/" '
      'xmlns="urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/"')


def tone(hz):
    """A mono 16-bit WAV of `hz` (whole Hz, so one second repeats without a click)."""
    from math import sin, pi
    one = b"".join(struct.pack("<h", int(9000 * sin(2 * pi * hz * i / RATE))) for i in range(RATE))
    buf = io.BytesIO()
    with wave.open(buf, "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(RATE)
        w.writeframes(one * SECONDS)
    return buf.getvalue()


def png(rgb, size=64):
    """A solid-colour PNG."""
    def chunk(kind, data):
        c = kind + data
        return struct.pack(">I", len(data)) + c + struct.pack(">I", zlib.crc32(c))
    row = b"\0" + bytes(rgb) * size
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", size, size, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(row * size)) + chunk(b"IEND", b""))


class Library:
    """folders: id -> (parent, title); songs: id -> dict; order: id -> children ids; files: path -> (type, bytes)."""

    def __init__(self):
        self.folders = {"0": (None, "Root")}
        self.songs = {}
        self.order = {"0": []}
        self.files = {}
        pitch = iter(range(220, 2000, 55))   # a different pitch for every song made

        def folder(fid, parent, title):
            self.folders[fid] = (parent, title)
            self.order[fid] = []
            self.order[parent].append(fid)

        def song(sid, parent, title, artist="", album="", mime="audio/wav", length=True, art="", wav=None, path=None):
            path = path or "/media/%s.wav" % sid
            if wav is None:
                wav = tone(next(pitch))
            if path:
                self.files[path] = (mime, wav)
            self.songs[sid] = dict(parent=parent, title=title, artist=artist, album=album, mime=mime,
                                   length=length, art=art, path=path, size=len(wav))
            self.order[parent].append(sid)

        folder("1", "0", "Albums")
        for a, rgb in enumerate([(200, 60, 60), (60, 160, 90), None], 1):
            fid = "1$%d" % a
            folder(fid, "1", "Test Album %d" % a)
            art = ""
            if rgb:
                art = "/art/%d.png" % a
                self.files[art] = ("image/png", png(rgb))
            for n in range(1, 4):
                song("a%ds%d" % (a, n), fid, "Song %d.%d" % (a, n), "Test Artist %d" % a, "Test Album %d" % a,
                     length=(a, n) != (2, 2), art=art)
        # Real servers list a folder's cover.jpg as an item: counted in the total, left out by the client.
        self.order["1$1"].append("pic")
        folder("2", "0", "Not playable")
        song("np1", "2", "Good song", "Test Artist 4", "Mixed")
        song("np2", "2", "Song in MP4", "Test Artist 4", "Mixed", mime="audio/mp4", wav=tone(440), path="/media/np2.m4a")
        folder("3", "0", "Empty")
        folder("4", "0", "Many")
        many = tone(330)
        for n in range(1, 3001):
            song("m%d" % n, "4", "Many %04d" % n, "Test Artist 5", "Many", wav=many, path="/media/many.wav")
        song("gone", "0", "Missing song", "Test Artist 6", "Gone", mime="audio/mpeg", path="")
        self.songs["gone"]["path"] = "/media/gone.mp3"   # in no file table, so it answers 404

    def didl(self, ids, base):
        out = ["<DIDL-Lite %s>" % NS]
        for i in ids:
            if i in self.folders:
                parent, title = self.folders[i]
                out.append('<container id="%s" parentID="%s" restricted="1" searchable="1" childCount="%d">'
                           "<dc:title>%s</dc:title><upnp:class>object.container.storageFolder</upnp:class></container>"
                           % (html.escape(i), html.escape(parent or "-1"), len(self.order[i]), html.escape(title)))
                continue
            if i == "pic":
                out.append('<item id="pic" parentID="1$1" restricted="1"><dc:title>cover</dc:title>'
                           "<upnp:class>object.item.imageItem.photo</upnp:class></item>")
                continue
            s = self.songs[i]
            art = ("<upnp:albumArtURI>%s</upnp:albumArtURI>" % html.escape(base + s["art"])) if s["art"] else ""
            dur = ' duration="0:00:%02d.000"' % SECONDS if s["length"] else ""
            out.append('<item id="%s" parentID="%s" restricted="1"><dc:title>%s</dc:title>'
                       "<upnp:class>object.item.audioItem.musicTrack</upnp:class><dc:creator>%s</dc:creator>"
                       "<upnp:artist>%s</upnp:artist><upnp:album>%s</upnp:album>%s"
                       '<res size="%d"%s protocolInfo="http-get:*:%s:*">%s</res></item>'
                       % (i, s["parent"], html.escape(s["title"]), html.escape(s["artist"]), html.escape(s["artist"]),
                          html.escape(s["album"]), art, s["size"], dur, s["mime"], html.escape(base + s["path"])))
        out.append("</DIDL-Lite>")
        return "".join(out)

    def search(self, criteria):
        """Songs whose title, artist or album holds the first quoted word of the client's criteria."""
        m = re.search(r'dc:title contains "((?:[^"\\]|\\.)*)"', criteria)
        word = re.sub(r"\\(.)", r"\1", m.group(1)).lower() if m else ""
        return [i for i, s in self.songs.items() if word in (s["title"] + "\0" + s["artist"] + "\0" + s["album"]).lower()]


def soap_reply(action, body):
    return ('<?xml version="1.0" encoding="utf-8"?><s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/" '
            's:encodingStyle="http://schemas.xmlsoap.org/soap/encoding/"><s:Body><u:%sResponse '
            'xmlns:u="urn:schemas-upnp-org:service:ContentDirectory:1">%s</u:%sResponse></s:Body></s:Envelope>'
            % (action, body, action))


def soap_fault(code, text):
    return ('<?xml version="1.0" encoding="utf-8"?><s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/">'
            "<s:Body><s:Fault><faultcode>s:Client</faultcode><faultstring>UPnPError</faultstring><detail>"
            '<UPnPError xmlns="urn:schemas-upnp-org:control-1-0"><errorCode>%d</errorCode>'
            "<errorDescription>%s</errorDescription></UPnPError></detail></s:Fault></s:Body></s:Envelope>" % (code, text))


class Handler(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    note = ""

    def description(self):
        return ('<?xml version="1.0"?><root xmlns="urn:schemas-upnp-org:device-1-0"><specVersion><major>1</major>'
                "<minor>0</minor></specVersion><device><deviceType>urn:schemas-upnp-org:device:MediaServer:1</deviceType>"
                "<friendlyName>Cinder test server</friendlyName><manufacturer>none</manufacturer>"
                "<modelName>fake_media_server</modelName><UDN>%s</UDN><serviceList><service>"
                "<serviceType>urn:schemas-upnp-org:service:ContentDirectory:1</serviceType>"
                "<serviceId>urn:upnp-org:serviceId:ContentDirectory</serviceId><controlURL>/ctl/ContentDir</controlURL>"
                "<eventSubURL>/evt/ContentDir</eventSubURL><SCPDURL>/scpd/ContentDir.xml</SCPDURL></service>"
                "</serviceList></device></root>" % UDN)

    def send(self, code, ctype, body, head_only=False):
        self.send_response(code)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Connection", "close")
        self.end_headers()
        if not head_only:
            self.wfile.write(body)
        self.close_connection = True

    def log_request(self, code="-", size="-"):
        print("%s %s %s %s%s -> %s" % (time.strftime("%H:%M:%S"), self.client_address[0], self.command, self.path,
                                        self.note, code), flush=True)

    def log_message(self, *a):
        pass

    def do_GET(self, head_only=False):
        if self.path == "/desc.xml":
            return self.send(200, 'text/xml; charset="utf-8"', self.description().encode(), head_only)
        f = self.server.lib.files.get(self.path)
        if f:
            return self.send(200, f[0], f[1], head_only)
        self.send(404, "text/plain", b"not found", head_only)

    def do_HEAD(self):
        self.do_GET(True)

    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("Content-Length") or 0)).decode("utf-8", "replace")
        if self.path != "/ctl/ContentDir":
            return self.send(404, "text/plain", b"not found")
        action = re.search(r"<(?:\w+:)?(\w+)\s", body)
        action = (self.headers.get("SOAPACTION", "").strip('"').split("#")[-1]) or (action and action.group(1)) or ""

        def arg(name, default=""):
            m = re.search(r"<%s>(.*?)</%s>" % (name, name), body, re.S)
            return html.unescape(m.group(1)) if m else default

        lib = self.server.lib
        base = "http://%s" % (self.headers.get("Host") or "%s:%d" % self.server.server_address)
        if action not in ("Browse", "Search"):
            self.note = " %s" % action
            return self.send(500, 'text/xml; charset="utf-8"', soap_fault(401, "Invalid Action").encode())
        if action == "Browse":
            if self.server.slow:
                time.sleep(self.server.slow)
            oid = arg("ObjectID")
            if oid not in lib.folders and oid not in lib.songs:
                self.note = " Browse %r" % oid
                return self.send(500, 'text/xml; charset="utf-8"', soap_fault(701, "No such object").encode())
            ids = [oid] if arg("BrowseFlag") == "BrowseMetadata" else lib.order.get(oid, [])
            self.note = " Browse %r" % oid
        else:
            ids = lib.search(arg("SearchCriteria"))
            self.note = " Search %r" % arg("SearchCriteria")[-60:]
        start, count = int(arg("StartingIndex", "0") or 0), int(arg("RequestedCount", "0") or 0)
        page = ids[start:start + count] if count else ids[start:]
        self.note += " [%d+%d of %d]" % (start, len(page), len(ids))
        result = lib.didl(page, base)
        self.send(200, 'text/xml; charset="utf-8"', soap_reply(
            action, "<Result>%s</Result><NumberReturned>%d</NumberReturned><TotalMatches>%d</TotalMatches>"
                    "<UpdateID>1</UpdateID>" % (html.escape(result), len(page), len(ids))).encode())


class Server(http.server.ThreadingHTTPServer):
    daemon_threads = True

    def handle_error(self, request, client_address):
        print("%s %s dropped: %s" % (time.strftime("%H:%M:%S"), client_address[0], sys.exc_info()[1]), flush=True)


def ssdp(ip, port, stop, udn=UDN, device="MediaServer", service="ContentDirectory"):
    """Answer M-SEARCH for a media server (or another device) on the interface that has `ip`."""
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    if hasattr(socket, "SO_REUSEPORT"):
        s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEPORT, 1)
    s.bind(("", 1900))
    s.setsockopt(socket.IPPROTO_IP, socket.IP_ADD_MEMBERSHIP, socket.inet_aton(GROUP) + socket.inet_aton(ip))
    s.settimeout(0.5)
    mine = ("ssdp:all", "upnp:rootdevice", udn, "urn:schemas-upnp-org:device:%s:1" % device,
            "urn:schemas-upnp-org:service:%s:1" % service)
    while not stop.is_set():
        try:
            data, peer = s.recvfrom(2048)
        except socket.timeout:
            continue
        except OSError:
            break
        text = data.decode("latin-1")
        if not text.upper().startswith("M-SEARCH"):
            continue
        st = next((l.split(":", 1)[1].strip() for l in text.split("\r\n") if l.lower().startswith("st:")), "")
        hit = st in mine
        print("%s %s M-SEARCH %s -> %s" % (time.strftime("%H:%M:%S"), peer[0], st, "answered" if hit else "ignored"), flush=True)
        if hit:
            usn = udn if st == udn else "%s::%s" % (udn, st)
            s.sendto(("HTTP/1.1 200 OK\r\nCACHE-CONTROL: max-age=1800\r\nEXT:\r\nLOCATION: http://%s:%d/desc.xml\r\n"
                      "SERVER: Linux UPnP/1.0 fake_media_server/1\r\nST: %s\r\nUSN: %s\r\n\r\n"
                      % (ip, port, st, usn)).encode(), peer)
    s.close()


def lan_ip():
    """The address this PC uses towards the LAN (connect on UDP sends nothing)."""
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    try:
        s.connect(("192.0.2.1", 9))
        return s.getsockname()[0]
    except OSError:
        return "127.0.0.1"
    finally:
        s.close()


def selftest():
    import urllib.request
    import urllib.error

    srv = Server(("127.0.0.1", 0), Handler)
    srv.lib, srv.slow = Library(), 0
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    base = "http://127.0.0.1:%d" % srv.server_address[1]

    def get(path, data=None, action=None):
        req = urllib.request.Request(base + path, data=data, headers={"SOAPACTION": '"urn:schemas-upnp-org:service:ContentDirectory:1#%s"' % action} if action else {})
        return urllib.request.urlopen(req, timeout=10)

    def ask(action, **a):
        args = "".join("<%s>%s</%s>" % (k, html.escape(str(v)), k) for k, v in a.items())
        body = ("<s:Envelope><s:Body><u:%s xmlns:u=\"urn:schemas-upnp-org:service:ContentDirectory:1\">%s</u:%s>"
                "</s:Body></s:Envelope>" % (action, args, action)).encode()
        xml = get("/ctl/ContentDir", body, action).read().decode()
        return html.unescape(re.search(r"<Result>(.*?)</Result>", xml, re.S).group(1)), xml

    ok = True

    def check(what, cond):
        nonlocal ok
        print("  %-40s %s" % (what, "ok" if cond else "FAIL"))
        ok = ok and bool(cond)

    d = get("/desc.xml").read().decode()
    check("description has ContentDirectory", "service:ContentDirectory:1" in d and "/ctl/ContentDir" in d)
    root, _ = ask("Browse", ObjectID="0", BrowseFlag="BrowseDirectChildren", Filter="*", StartingIndex=0, RequestedCount=200)
    check("root lists 4 folders and a song", root.count("<container") == 4 and root.count("<item") == 1)
    albums, _ = ask("Browse", ObjectID="1$1", BrowseFlag="BrowseDirectChildren", Filter="*", StartingIndex=0, RequestedCount=200)
    check("album has 3 songs, a cover, a picture", albums.count("musicTrack") == 3 and "albumArtURI" in albums
          and albums.count("imageItem") == 1)
    _, xml = ask("Browse", ObjectID="4", BrowseFlag="BrowseDirectChildren", Filter="*", StartingIndex=2990, RequestedCount=200)
    check("paging: last 10 of 3000", "<NumberReturned>10<" in xml and "<TotalMatches>3000<" in xml)
    _, xml = ask("Browse", ObjectID="3", BrowseFlag="BrowseDirectChildren", Filter="*", StartingIndex=0, RequestedCount=200)
    check("empty folder", "<NumberReturned>0<" in xml)
    crit = 'upnp:class derivedfrom "object.item.audioItem" and (dc:title contains "song 2.2" or upnp:artist contains "song 2.2" or upnp:album contains "song 2.2")'
    found, _ = ask("Search", ContainerID="0", SearchCriteria=crit, Filter="*", StartingIndex=0, RequestedCount=200)
    check("search finds one song", found.count("<item") == 1 and "Song 2.2" in found and "duration" not in found)
    url = re.search(r'protocolInfo="http-get:\*:audio/wav:\*">([^<]*)<', albums).group(1).replace("&amp;", "&")
    r = get(url[len(base):])
    body = r.read()
    check("song: wav, length matches", r.headers["Content-Type"] == "audio/wav" and len(body) == int(r.headers["Content-Length"])
          and body[:4] == b"RIFF")
    art = re.search(r"<upnp:albumArtURI>([^<]*)<", albums).group(1)
    r = get(art[len(base):])
    check("cover is a PNG", r.headers["Content-Type"] == "image/png" and r.read(8) == b"\x89PNG\r\n\x1a\n")
    try:
        get("/media/gone.mp3")
        check("missing song is 404", False)
    except urllib.error.HTTPError as e:
        check("missing song is 404", e.code == 404)
    srv.shutdown()
    print("OK" if ok else "FAILED")
    return 0 if ok else 1


def main():
    p = argparse.ArgumentParser(description="A made-up DLNA/UPnP music server for testing the player's client.")
    p.add_argument("--ip", help="LAN address to serve on (default: the one this PC uses towards the LAN)")
    p.add_argument("--port", type=int, default=0, help="HTTP port (0 = any)")
    p.add_argument("--slow", type=float, default=0, metavar="SECONDS", help="delay every Browse")
    p.add_argument("--selftest", action="store_true", help="serve on 127.0.0.1, ask it over HTTP, print OK")
    a = p.parse_args()
    if a.selftest:
        return selftest()
    ip = a.ip or lan_ip()
    srv = Server((ip, a.port), Handler)
    srv.lib, srv.slow = Library(), a.slow
    port = srv.server_address[1]
    stop = threading.Event()
    threading.Thread(target=ssdp, args=(ip, port, stop), daemon=True).start()
    print("fake media server on http://%s:%d/desc.xml (SSDP on %s:1900)" % (ip, port, GROUP), flush=True)
    try:
        srv.serve_forever()
    except KeyboardInterrupt:
        pass
    stop.set()
    return 0


if __name__ == "__main__":
    sys.exit(main())
