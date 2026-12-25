# Connect your certificate website to LaserDesk

When a certificate is finished on your website, its DXF tag appears in LaserDesk's **Inbox** on the
laser laptop within a few seconds. Open it, press **Mark (F2)**, and the website records that the tag
was marked. You no longer need a USB stick.

```
 Website (Flask)                                 Laser laptop (LaserDesk)
 ───────────────                                 ─────────────────────────
 certificate finished                             every 10 s: "anything new?"
   └─ bridge.publish(id, dxf)  ──► /api/laserdesk/tags ◄──┘
                                   /tags/<id>/dxf      ──► Inbox: "Certificate 0042"  (New)
                                   /tags/<id>/status   ◄── received → opened → marked
```

LaserDesk always starts the connection. The laser laptop only needs normal internet access, with no
open ports and no firewall changes.

There are two ways to connect a website (the third way, *Watch a folder*, needs no website at all: see the README).

---

## Option A: LaserDesk add-on on your Flask website

### 1. Copy the add-on

Copy `website_addon/laserdesk_bridge.py` into your Flask project, next to `app.py`. It only
needs Flask.

### 2. Create a secret token

```
python -c "import secrets; print(secrets.token_urlsafe(32))"
```

Put the token in your server's environment (or `.env`) as `LASERDESK_TOKEN`. Anyone with this
token can download your tags, so keep it private and only use the website over **HTTPS**.

### 3. Add three lines to your app

```python
import os
from laserdesk_bridge import LaserDeskBridge

bridge = LaserDeskBridge(app,
                          token=os.environ["LASERDESK_TOKEN"],
                          folder=os.path.join(app.instance_path, "laser_tags"))
```

If you use an app factory (`create_app()`), create `bridge = LaserDeskBridge(token=..., folder=...)`
at module level and call `bridge.init_app(app)` inside the factory. If the site uses Flask-WTF
CSRF protection, the add-on exempts its own API automatically.

### 4. Publish each tag when the certificate is finished

Your website already creates the final DXF for download. Wherever that happens, add one call:

```python
# example: the code that finishes a certificate
dxf_bytes = build_tag_dxf(cert)              # your existing function (bytes, text, or a file path)
bridge.publish(tag_id=cert.number,           # unique id, e.g. "2026-0042"
               dxf=dxf_bytes,
               title=f"Certificate {cert.number}",
               meta={"customer": cert.customer_name})
```

If the DXF is only created when someone clicks *Download*, move that code into a small function
and call it both from the download route and from `bridge.publish(...)`.

### 4b. Smart templates: send data instead of a DXF (optional)

Instead of building a DXF on the website, send only the values. LaserDesk fills them into a tag design
saved on the laser laptop, so every tag looks the same and the design is changed in one place.

```python
bridge.publish_data(tag_id=cert.number,
                    fields={"cert_no": cert.number,
                            "customer": cert.customer_name,      # Arabic text is fine
                            "date": cert.finished_at.strftime("%Y-%m-%d")},
                    template="standard",                        # template name in LaserDesk (optional)
                    title=f"Certificate {cert.number}")
```

In LaserDesk, design the tag once with fields in braces, for example a text `Certificate {cert_no}`,
a text `{customer}` and a QR code `https://your-site.com/verify/{cert_no}`. Then use
**Templates**, *Save this design as a template*, and name it `standard`. There you can also type sample
values and press *Make a tag from it* to preview the design. If the website doesn't name a template, LaserDesk uses the default template
chosen in **Templates** (*Use as the usual one*).

Both kinds can be used side by side: `publish()` for DXF tags and `publish_data()` for template tags.

**Already storing tags in your database?** Use adapter mode instead of a folder:

```python
bridge = LaserDeskBridge(app, token=os.environ["LASERDESK_TOKEN"],
    list_tags=lambda status, since: [
        {"id": c.number, "title": f"Certificate {c.number}", "created_at": c.finished_at.isoformat(),
         "status": c.laser_status or "pending"}
        for c in Certificate.query.filter_by(laser_status=None if status == "pending" else status)],
    get_dxf=lambda tag_id: build_tag_dxf(Certificate.query.filter_by(number=tag_id).one()),
    on_status=lambda tag_id, status, info: save_laser_status(tag_id, status, info.get("machine")))
```

### 5. Show the laser status on your website (optional)

```python
s = bridge.status(cert.number)   # {"status": "marked", "history": [{"status": "marked", "at": "...", "machine": "Laser 1"}, ...]}
```

### 6. Check that it works

```
curl -H "Authorization: Bearer YOUR_TOKEN" https://your-site.com/api/laserdesk/ping
```

The answer should be `{"ok": true, "service": "laserdesk-bridge", ...}`.

### 7. Connect LaserDesk

On the laser laptop: **Inbox → Settings → My website, with the LaserDesk add-on**

1. Tick **Fetch new tags by itself**.
2. Enter the website address (`https://your-site.com`), the token and a
   machine name such as `Laser 1`.
3. Press **Test the connection**. It should say *It works*. Then press **Save**.

New tags now appear in the **Inbox** tab on the right. The taskbar button flashes and the tab shows
*Inbox (1)*.

---

## Option B: sign in with username and password (no website changes)

Use this if you can't change the website yet. LaserDesk signs in like your browser and downloads
every DXF link it finds on one page.

**Inbox → Settings → A website with a login page**

| Field | Example |
|---|---|
| Login page | `https://your-site.com/login` |
| User name / Password | the account you use in the browser |
| Page with tags | the page that lists finished certificates with their *Download DXF* links |
| Links to DXF | leave the default. It matches links ending in `.dxf` and links with "DXF" in their text |

Login forms with CSRF tokens (Flask-WTF) are handled automatically. If the website uses an unusual
login (two-factor, captcha, single sign-on), Option B won't work. Use Option A instead.

With Option B the website doesn't learn which tags were marked, because a plain website has no
place to receive that.

---

## Inbox options (both modes)

| Option | What it does |
|---|---|
| Check every | how often LaserDesk asks the website (default 10 s) |
| Open a new tag by itself | opens a new tag as soon as it arrives, when the field is empty or its tags are marked. It never replaces a design with unsaved changes, and never marks |
| Keep the place it has in its file | centre in the field, or keep the DXF's own coordinates (use this if your DXF is already positioned for your fixture) |
| Pen for drawings | which pen (speed/power/frequency) the tag uses |
| Fill closed shapes | fills closed outlines with the given spacing and angle (for filled text and logos) |
| Fixed parts from | a `.gfm` file whose pens, and optional fixed parts like a logo or border, are used for every tag |
| Tell the website when a tag is marked | sends received → opened → marked back to the website (Option A) |

Received files are kept in the LaserDesk settings folder: `%APPDATA%\LaserDesk\inbox`.

## Try it before touching your real website

```
cd website_addon
pip install flask
python demo_site.py
```

It prints a token. In LaserDesk, connect to `http://<that-pc's-IP>:5000` with that token, then
click **Publish a sample tag** on the demo page. The tag appears in the Inbox, and after you mark it
the demo page shows *marked · Laser 1*.

## API reference

All requests need the header `Authorization: Bearer <token>`.

| Method | Path | Result |
|---|---|---|
| GET | `/api/laserdesk/ping` | `{"ok": true, "service": "laserdesk-bridge", "version": 1, "site": "..."}` |
| GET | `/api/laserdesk/tags?status=pending\|received\|opened\|marked\|failed\|all&limit=100` | `{"ok": true, "tags": [...]}`. DXF tags: `{"id", "kind": "dxf", "title", "filename", "created_at", "size", "sha256", "status", "meta", "download_url"}`. Data tags: `{"id", "kind": "data", "title", "template", "fields", "created_at", "status", "meta"}` |
| GET | `/api/laserdesk/tags/<id>/dxf` | the DXF file |
| POST | `/api/laserdesk/tags/<id>/status` | body `{"status": "received\|opened\|marked\|failed", "machine": "Laser 1", "message": "", "count": 1}` |

LaserDesk checks each download against its SHA-256 checksum and rejects anything that isn't a DXF.
