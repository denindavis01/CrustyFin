"""Self-test for the fake server, the proxy and the connection counter. Starts its own copies on spare ports."""
import json
import socket
import subprocess
import sys
import time
import unittest
import urllib.error
import urllib.request
from pathlib import Path

HERE = Path(__file__).parent
A, B, COUNTER, PROXY = 28096, 28097, 28099, 28098
AUTH = {"Authorization": 'MediaBrowser Client="t", Token="fake-token"'}


def ask(port, path, method="GET", body=None, headers=AUTH):
    data = json.dumps(body).encode() if body is not None else (b"" if method == "POST" else None)
    req = urllib.request.Request(f"http://127.0.0.1:{port}{path}", data=data, method=method, headers=headers or {})
    try:
        with urllib.request.urlopen(req, timeout=10) as r:
            raw = r.read()
            return r.status, json.loads(raw) if raw and "json" in r.headers.get("Content-Type", "") else raw
    except urllib.error.HTTPError as err:
        return err.code, None


class Tests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        run = lambda *a: subprocess.Popen([sys.executable, str(HERE / a[0]), *a[1:]], stdout=subprocess.DEVNULL)
        cls.procs = [run("fake_jellyfin.py", "--port", str(A), "--twin", str(B)), run("tcp_counter.py", str(COUNTER)),
                     run("proxy.py", "--listen", str(PROXY), "--target", f"http://127.0.0.1:{A}", "--segments")]
        for port in (A, B, COUNTER, PROXY):
            for _ in range(100):
                try:
                    socket.create_connection(("127.0.0.1", port), 0.2).close()
                    break
                except OSError:
                    time.sleep(0.05)

    @classmethod
    def tearDownClass(cls):
        for proc in cls.procs:
            proc.terminate()
            proc.wait()

    def setUp(self):
        for port in (A, B):
            ask(port, "/__reset", "POST")

    def test_paging_and_ids(self):
        _, one = ask(A, "/Items?IncludeItemTypes=Movie&Limit=500")
        _, two = ask(A, "/Items?IncludeItemTypes=Movie&Limit=500&StartIndex=500")
        self.assertEqual((one["TotalRecordCount"], len(one["Items"]), len(two["Items"])), (5020, 500, 500))
        self.assertFalse({i["Id"] for i in one["Items"]} & {i["Id"] for i in two["Items"]})
        self.assertGreaterEqual(len(two["Items"][0]["MediaStreams"]), 3)
        self.assertEqual(ask(A, "/Items/" + two["Items"][3]["Id"])[1]["Name"], two["Items"][3]["Name"])

    def test_twin_shares_every_second_movie(self):
        movies = lambda p: {i["ProviderIds"]["Tmdb"]: i for i in ask(p, "/Items?IncludeItemTypes=Movie&Limit=120")[1]["Items"]
                            if i["ProviderIds"]}
        a, b = movies(A), movies(B)
        shared = a.keys() & b.keys()
        self.assertEqual(len(shared), 50)
        self.assertTrue(all(a[k]["Name"] == b[k]["Name"] and a[k]["Id"] != b[k]["Id"] for k in shared))

    def test_youtube_mixes_into_movies(self):
        views = ask(A, "/UserViews")[1]["Items"]
        clips = ask(A, "/Items?ParentId=" + views[2]["Id"])[1]["Items"]
        latest = ask(A, "/Items/Latest?IncludeItemTypes=Movie")[1]
        self.assertTrue({c["Id"] for c in clips} & {i["Id"] for i in latest})
        self.assertRegex(views[2]["Id"], r"^[0-9a-f]{32}$")

    def test_faults(self):
        self.assertEqual(ask(A, "/Users/Me", headers=None)[0], 401)
        ask(A, "/__fault", "POST", {"mode": "unauthorized_page2"})
        self.assertEqual(ask(A, "/Items?IncludeItemTypes=Movie&Limit=5")[0], 200)
        self.assertEqual(ask(A, "/Items?IncludeItemTypes=Movie&Limit=5&StartIndex=5")[0], 401)
        ask(A, "/__fault", "POST", {"mode": "unauthorized", "path": "FavoriteItems"})
        self.assertEqual(ask(A, "/Users/Me")[0], 200)
        self.assertEqual(ask(A, "/UserFavoriteItems/" + "0" * 32, "POST")[0], 401)
        ask(A, "/__fault", "POST", {"mode": "offline"})
        with self.assertRaises(OSError):
            ask(A, "/System/Info/Public")
        self.assertEqual(ask(B, "/Users/Me")[0], 200)

    def test_expiry_lasts(self):
        ask(A, "/__fault", "POST", {"mode": "expires_on_page2"})
        self.assertEqual(ask(A, "/Users/Me")[0], 200)
        self.assertEqual(ask(A, "/Items?startIndex=500&limit=10")[0], 401)
        self.assertEqual(ask(A, "/Users/Me")[0], 401)

    def test_state_and_log(self):
        item = ask(A, "/Items?IncludeItemTypes=Movie&Limit=1&StartIndex=40")[1]["Items"][0]["Id"]
        self.assertTrue(ask(A, f"/UserPlayedItems/{item}", "POST")[1]["Played"])
        self.assertTrue(ask(A, f"/Items/{item}")[1]["UserData"]["Played"])
        ask(A, f"/Items/{item}?ApiKey=x")
        log = ask(A, "/__log")[1]
        self.assertTrue(log[-1]["token_in_url"] and not log[-2]["token_in_url"])

    def test_counter_sees_redirects(self):
        ask(COUNTER, "/reset", "POST")
        ask(A, "/__fault", "POST", {"redirect_images": f"http://127.0.0.1:{COUNTER}/leak"})
        ask(A, f"/Items/{'0' * 32}/Images/Primary")
        self.assertEqual(ask(COUNTER, "/count")[1], b"1")
        ask(COUNTER, "/reset", "POST")
        self.assertEqual(ask(COUNTER, "/count")[1], b"0")

    def test_playlists_can_point_elsewhere(self):
        text = ask(A, "/__hls/segment.m3u8?to=http://10.0.2.2:9999/s.ts")[1].decode()
        self.assertIn("http://10.0.2.2:9999/s.ts", text.splitlines())

    def test_proxy_injects_segments_and_streams(self):
        kinds = [s["Type"] for s in ask(PROXY, "/MediaSegments/" + "0" * 32)[1]["Items"]]
        self.assertEqual(kinds, ["Recap", "Intro", "Outro"])
        self.assertEqual(ask(PROXY, "/Items?IncludeItemTypes=Movie&Limit=3")[1]["TotalRecordCount"], 5020)


if __name__ == "__main__":
    unittest.main()
