#!/usr/bin/env python3
"""fake_speaker.py — a made-up DLNA/UPnP speaker, to cast to without a real one in the room.

It takes what the player sends (player/cinder-core/src/cast.rs), fetches the start of each song and its
cover as a speaker would, keeps time, and makes no sound. It prints every request, so what the player
asked for and when can be read afterwards. How it behaves changes while it runs:

    curl http://IP:PORT/mode/hang    takes connections and does not answer (a speaker that has hung)
    curl http://IP:PORT/mode/slow    takes 3 s over a Stop
    curl http://IP:PORT/mode/ok      answers again, at once
    curl http://IP:PORT/mode/stop    the song stops, as when someone presses stop on the speaker

    tools/fake_speaker.py                 on this PC's LAN address, as "Test speaker"
    tools/fake_speaker.py --fast 20       songs pass 20 times as fast: an album ends within minutes
    tools/fake_speaker.py --selftest      on 127.0.0.1, ask it over HTTP, print OK

Python standard library only. WSL's network does not see the player's search: use Windows Python.
"""
import argparse
import html
import http.server
import re
import sys
import threading
import time
import urllib.request

from fake_media_server import Server, lan_ip, ssdp

UDN = "uuid:5c1f0a52-7d3e-4b8a-9a61-0c1de2a7f002"
DESC = """<?xml version="1.0"?><root xmlns="urn:schemas-upnp-org:device-1-0"><device>
<deviceType>urn:schemas-upnp-org:device:MediaRenderer:1</deviceType><friendlyName>Test speaker</friendlyName>
<modelName>fake_speaker.py</modelName><UDN>%s</UDN><serviceList>
<service><serviceType>urn:schemas-upnp-org:service:AVTransport:1</serviceType><controlURL>/av</controlURL></service>
<service><serviceType>urn:schemas-upnp-org:service:RenderingControl:1</serviceType><controlURL>/rc</controlURL></service>
</serviceList></device></root>""" % UDN


def hms(s):
    return "%d:%02d:%02d" % (s // 3600, s // 60 % 60, s % 60)


def secs(t):
    h, m, s = t.split(":")
    return int(h) * 3600 + int(m) * 60 + float(s)


class Speaker:
    """What plays, and where it is."""

    def __init__(self, fast=1):
        self.lock, self.fast, self.hung = threading.Lock(), fast, False
        self.stop_s = 0
        self.uri, self.dur, self.state, self.at, self.since, self.volume = "", 0, "NO_MEDIA_PRESENT", 0, 0, 20

    def pos(self):
        """Seconds into the song; at its end it stops, back at 0:00, as a Sonos does."""
        if self.state != "PLAYING":
            return self.at
        p = self.at + (time.monotonic() - self.since) * self.fast
        if self.dur and p >= self.dur:
            self.state, self.at = "STOPPED", 0
            return 0
        return p

    def move(self, state, at):
        self.state, self.at, self.since = state, at, time.monotonic()

    def do(self, action, arg):
        """One SOAP action: the inside of its answer."""
        with self.lock:
            pos = self.pos()
            if action == "SetAVTransportURI":
                meta = arg("CurrentURIMetaData")
                d = re.search(r'duration="([\d:.]+)"', meta)
                self.uri, self.dur = arg("CurrentURI"), secs(d[1]) if d else 0
                self.move("STOPPED", 0)
                art = re.search(r"<upnp:albumArtURI>(.*?)<", meta)
                threading.Thread(target=fetch, args=(self.uri, art and html.unescape(art[1])), daemon=True).start()
            elif action == "Play":
                self.move("PLAYING", pos)
            elif action == "Pause":
                self.move("PAUSED_PLAYBACK", pos)
            elif action == "Stop":
                self.move("STOPPED", 0)
            elif action == "Seek":
                self.move(self.state, secs(arg("Target")))
            elif action == "SetVolume":
                self.volume = int(arg("DesiredVolume"))
            elif action == "GetVolume":
                return "<CurrentVolume>%d</CurrentVolume>" % self.volume
            elif action == "GetTransportInfo":
                return "<CurrentTransportState>%s</CurrentTransportState>" % self.state
            elif action == "GetPositionInfo":
                return ("<TrackDuration>%s</TrackDuration><TrackURI>%s</TrackURI><RelTime>%s</RelTime>"
                        % (hms(self.dur), html.escape(self.uri), hms(pos)))
            return ""


def say(words):
    t = time.time()
    print("%s.%03d %s" % (time.strftime("%H:%M:%S", time.localtime(t)), t % 1 * 1000, words), flush=True)


def fetch(*urls):
    """The first 64 KB of the song and its cover, as a speaker's first look."""
    for u in filter(None, urls):
        try:
            with urllib.request.urlopen(urllib.request.Request(u, headers={"Range": "bytes=0-65535"}), timeout=10) as r:
                say("  fetched %s: %d, %s, %d bytes" % (u.rsplit("/", 1)[1], r.status, r.headers["Content-Type"], len(r.read())))
        except OSError as e:
            say("  could not fetch %s: %s" % (u.rsplit("/", 1)[1], e))


class Handler(http.server.BaseHTTPRequestHandler):
    def answer(self, text, kind="text/xml"):
        body = text.encode()
        self.send_response(200)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        sp = self.server.speaker
        if self.path.startswith("/mode/"):
            mode = self.path[6:]
            sp.hung, sp.stop_s = mode == "hang", 3 if mode == "slow" else 0
            if mode == "stop":
                sp.do("Stop", None)
            say("mode %s" % mode)
            return self.answer(mode + "\n", "text/plain")
        self.answer(DESC)

    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("Content-Length", 0))).decode()
        action = self.headers.get("SOAPACTION", "").strip('"').split("#")[-1]
        sp = self.server.speaker
        if not action.startswith("Get") or sp.hung:
            say("%s%s" % (action, " (no answer)" if sp.hung else ""))
        while sp.hung:
            time.sleep(0.1)
        if action == "Stop" and sp.stop_s:
            time.sleep(sp.stop_s)
            say("  stopped, %d s later" % sp.stop_s)

        def arg(name):
            m = re.search(r"<%s>(.*?)</%s>" % (name, name), body, re.S)
            return html.unescape(m[1]) if m else ""
        inside = sp.do(action, arg)
        self.answer("<s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\"><s:Body><u:%sResponse>%s"
                    "</u:%sResponse></s:Body></s:Envelope>" % (action, inside, action))

    def log_message(self, *_):
        pass


def serve(ip, port, fast):
    srv = Server((ip, port), Handler)
    srv.speaker = Speaker(fast)
    return srv


def selftest():
    srv = serve("127.0.0.1", 0, 1000)
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    base = "http://127.0.0.1:%d" % srv.server_address[1]

    def ask(action, **args):
        body = "".join("<%s>%s</%s>" % (k, html.escape(v), k) for k, v in args.items()).encode()
        q = urllib.request.Request(base + "/av", body, {"SOAPACTION": '"urn:x#%s"' % action})
        return urllib.request.urlopen(q, timeout=5).read().decode()
    assert "Test speaker" in urllib.request.urlopen(base + "/desc.xml", timeout=5).read().decode()
    ask("SetAVTransportURI", CurrentURI=base + "/a.flac", CurrentURIMetaData='<res duration="0:01:40.000">')
    ask("Play")
    assert "PLAYING" in ask("GetTransportInfo")
    ask("Pause")
    ask("Seek", Target="0:00:30")
    assert "<RelTime>0:00:30<" in ask("GetPositionInfo")
    ask("Play")
    time.sleep(0.2)     # 200 s of its time: past the song's end
    assert "STOPPED" in ask("GetTransportInfo")
    urllib.request.urlopen(base + "/mode/hang", timeout=5).read()
    try:
        urllib.request.urlopen(urllib.request.Request(base + "/av", b"", {"SOAPACTION": "x#Stop"}), timeout=0.3)
        raise AssertionError("a hung speaker answered")
    except TimeoutError:
        pass
    print("OK")
    return 0


def main():
    p = argparse.ArgumentParser(description="A made-up DLNA/UPnP speaker for testing the player's Speakers page.")
    p.add_argument("--ip", help="LAN address to serve on (default: the one this PC uses towards the LAN)")
    p.add_argument("--port", type=int, default=8210)
    p.add_argument("--fast", type=float, default=1, metavar="TIMES", help="songs pass this many times as fast")
    p.add_argument("--selftest", action="store_true")
    a = p.parse_args()
    if a.selftest:
        return selftest()
    ip = a.ip or lan_ip()
    srv = serve(ip, a.port, a.fast)
    stop = threading.Event()
    threading.Thread(target=ssdp, args=(ip, a.port, stop, UDN, "MediaRenderer", "AVTransport"), daemon=True).start()
    print("Test speaker on http://%s:%d" % (ip, a.port), flush=True)
    try:
        srv.serve_forever()
    except KeyboardInterrupt:
        pass
    stop.set()
    return 0


if __name__ == "__main__":
    sys.exit(main())
