"""The websites for inbox.rs: the real add-on, and a plain site with a login page. Prints its address."""
import os, secrets, sys, threading
import flask
from werkzeug.serving import make_server
sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "..", "website_addon"))
from laserdesk_bridge import LaserDeskBridge

folder, TOKEN = sys.argv[1], "t0k3n-for-tests-123"
DXF = "0\nSECTION\n2\nENTITIES\n0\nLINE\n8\n0\n10\n0\n20\n0\n11\n10\n21\n5\n0\nCIRCLE\n8\n0\n10\n5\n20\n5\n40\n2\n0\nENDSEC\n0\nEOF\n"
app = flask.Flask("site")
app.secret_key = "x" * 32
app.config["SITE_NAME"] = "Certificates"
old = len(sys.argv) > 2  # a website that has not updated the add-on: only the address from before the new name
bridge = LaserDeskBridge(app, token=TOKEN, folder=folder, **({"url_prefix": "/api/galvoforge"} if old else {}))
PAGE = ('<html><form method="post"><input type="hidden" name="csrf_token" value="%s"><input type="email" name="email">'
        '<input type="password" name="pwd"><input type="submit" value="Sign in"></form></html>')


@app.get("/do/dxf/<path:n>")
def dxf(n):
    bridge.publish(n, DXF, title="Tag " + n, meta={"customer": "ACME"})
    return "ok"


@app.get("/do/data/<n>")
def data(n):
    bridge.publish_data(n, {"cert_no": n, "customer": "شركة {بغداد}"}, template="Standard")
    return "ok"


@app.route("/login", methods=["GET", "POST"])
def login():
    if flask.request.method == "POST":
        f = flask.request.form
        if f.get("csrf_token") != flask.session.get("csrf"):
            return "bad csrf", 400
        if (f.get("email"), f.get("pwd")) == ("office", "s3cret! ä&="):
            flask.session["user"] = 1
            return flask.redirect("/certificates")
    flask.session["csrf"] = secrets.token_hex(8)
    return PAGE % flask.session["csrf"]


@app.get("/certificates")
def certs():
    if "user" not in flask.session:
        return flask.redirect("/login")
    return ('<html><li>17 <a href="/cert/17/tag.dxf">Download DXF</a></li><li><a href="/cert/18/tag">Tag 18 (DXF)</a></li>'
            '<li><a href="https://elsewhere.example/evil.dxf">Other site</a></li><li><a href="/cert/18/pdf">PDF</a></li></html>')


@app.get("/cert/<int:n>/tag.dxf")
@app.get("/cert/<int:n>/tag")
def tag(n):
    if "user" not in flask.session:
        return flask.redirect("/login")
    return flask.Response(DXF, mimetype="application/dxf")


srv = make_server("127.0.0.1", 0, app, threaded=True)
print("http://127.0.0.1:%d" % srv.server_port, flush=True)
threading.Thread(target=lambda: (sys.stdin.read(), os._exit(0)), daemon=True).start()  # ends with the test
srv.serve_forever()
