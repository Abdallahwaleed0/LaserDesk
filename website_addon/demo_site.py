"""A tiny demo website to try the LaserDesk inbox before changing your real site.

    pip install flask
    python demo_site.py

Then in LaserDesk: File > Website inbox…  ->  address http://<this-pc-ip>:5000
and the token printed below.  Press "Publish a sample tag" on the web page and
watch it arrive in LaserDesk's Inbox.
"""
import math
import os
import secrets

from flask import Flask, redirect, render_template_string, url_for

from laserdesk_bridge import LaserDeskBridge

HERE = os.path.dirname(os.path.abspath(__file__))
TOKEN = os.environ.get("LASERDESK_TOKEN") or secrets.token_urlsafe(24)

app = Flask(__name__)
app.config["SITE_NAME"] = "Demo certificate site"
bridge = LaserDeskBridge(app, token=TOKEN, folder=os.path.join(HERE, "demo_tags"))


def sample_tag_dxf(number: int) -> str:
    """A 40 x 20 mm rounded tag outline with a hole and a frame - stands in for your real tag."""
    def lw(points, closed=True):
        out = ["0", "LWPOLYLINE", "8", "TAG", "90", str(len(points)), "70", "1" if closed else "0"]
        for x, y in points:
            out += ["10", "%.3f" % x, "20", "%.3f" % y]
        return out

    def rounded(x, y, w, h, r, n=8):
        pts = []
        for cx, cy, a0 in ((x + w - r, y + r, -90), (x + w - r, y + h - r, 0), (x + r, y + h - r, 90), (x + r, y + r, 180)):
            for i in range(n + 1):
                a = math.radians(a0 + 90 * i / n)
                pts.append((cx + r * math.cos(a), cy + r * math.sin(a)))
        return pts

    ents = lw(rounded(0, 0, 40, 20, 3)) + lw(rounded(2, 2, 36, 16, 2))
    ents += ["0", "CIRCLE", "8", "TAG", "10", "5", "20", "10", "40", "1.5"]
    # a simple bar pattern encoding the number so each tag differs
    for i, bit in enumerate(bin(number)[2:].zfill(10)):
        if bit == "1":
            x = 12 + i * 2.4
            ents += lw([(x, 6), (x + 1.2, 6), (x + 1.2, 14), (x, 14)])
    return "\n".join(["0", "SECTION", "2", "ENTITIES"] + ents + ["0", "ENDSEC", "0", "EOF", ""])


PAGE = """<!doctype html><title>Demo certificates</title>
<body style="font:16px system-ui;margin:40px;max-width:720px">
<h1>Demo certificate site</h1>
<p>LaserDesk address: <b>{{ request.host_url }}</b><br>Token: <code>{{ token }}</code></p>
<form method="post" action="{{ url_for('publish') }}" style="display:inline"><button style="padding:10px 18px">Publish a sample DXF tag</button></form>
<form method="post" action="{{ url_for('publish_data') }}" style="display:inline"><button style="padding:10px 18px">Publish a sample data tag</button></form>
<p style="color:#666">Data tags need a template in LaserDesk: design a tag with {cert_no} and {customer},
then File &gt; Save as template… and name it <b>standard</b>.</p>
<h2>Tags</h2><table cellpadding="6">
<tr><th align="left">Tag</th><th align="left">Status</th><th align="left">Last update</th></tr>
{% for t in tags %}<tr><td>{{ t.title }}</td><td>{{ t.status }}</td>
<td>{{ (t.history[-1].at if t.history else t.created_at)[:19].replace('T',' ') }}
{{ t.history[-1].machine if t.history and t.history[-1].machine else '' }}</td></tr>{% endfor %}
</table></body>"""


@app.get("/")
def index():
    return render_template_string(PAGE, token=TOKEN, tags=bridge.store.list("all"))


@app.post("/publish")
def publish():
    n = len(bridge.store.list("all")) + 1
    bridge.publish("DEMO-%04d" % n, sample_tag_dxf(n), title="Certificate DEMO-%04d" % n)
    return redirect(url_for("index"))


@app.post("/publish-data")
def publish_data():
    n = len(bridge.store.list("all")) + 1
    customers = ["شركة النور للفحص", "ACME Steel Ltd", "مصفى الدورة", "Basra Oil Co."]
    bridge.publish_data("DATA-%04d" % n, {"cert_no": "2026-%04d" % n, "customer": customers[n % 4],
                                          "date": "2026-12-03"},
                        template="standard", title="Certificate 2026-%04d" % n)
    return redirect(url_for("index"))


if __name__ == "__main__":
    print("LaserDesk token:", TOKEN)
    app.run(host="0.0.0.0", port=5000)
