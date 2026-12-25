"""LaserDesk bridge for Flask websites.

Lets the LaserDesk laser program collect finished certificate tags (DXF)
from your website automatically, and report back when each tag is marked.

Single file, depends only on Flask.  Copy it into your project.

Folder mode (simplest)
----------------------
    from laserdesk_bridge import LaserDeskBridge

    bridge = LaserDeskBridge(app, token=os.environ["LASERDESK_TOKEN"],
                              folder=os.path.join(app.instance_path, "laser_tags"))

    # where your code finishes a certificate and has the DXF:
    bridge.publish(tag_id=cert.number, dxf=dxf_bytes,           # bytes, str or a file path
                   title=f"Certificate {cert.number}",
                   meta={"customer": cert.customer})

Smart templates (send data instead of a DXF)
--------------------------------------------
    bridge.publish_data(tag_id=cert.number,
                        fields={"cert_no": cert.number, "customer": cert.customer, "date": "2026-12-03"},
                        template="standard",            # name of a template saved in LaserDesk
                        title=f"Certificate {cert.number}")

Adapter mode (tags already live in your database)
-------------------------------------------------
    bridge = LaserDeskBridge(app, token=...,
        list_tags=lambda status, since: [...],    # list of dicts: id, title, filename, created_at, status
        get_dxf=lambda tag_id: dxf_bytes_or_path,
        on_status=lambda tag_id, status, info: ...)   # optional: save "received"/"marked"

Endpoints (all need the header  Authorization: Bearer <token>)
--------------------------------------------------------------
    GET  /api/laserdesk/ping
    GET  /api/laserdesk/tags?status=pending|all&limit=100
    GET  /api/laserdesk/tags/<id>/dxf
    POST /api/laserdesk/tags/<id>/status    {"status": "received|opened|marked|failed", "machine": "...", "message": "..."}

"pending" = published but not yet received by LaserDesk.
"""
from __future__ import annotations

import hashlib
import hmac
import json
import os
import re
import tempfile
import threading
from datetime import datetime, timezone
from typing import Any, Callable, Dict, List, Optional, Union

from flask import Blueprint, abort, current_app, jsonify, request, send_file

API_VERSION = 1
STATUSES = ("pending", "received", "opened", "marked", "failed")
_ID_RE = re.compile(r"[^A-Za-z0-9._-]+")


def _now() -> str:
    return datetime.now(timezone.utc).isoformat(timespec="microseconds")


def safe_id(tag_id: Any) -> str:
    s = _ID_RE.sub("_", str(tag_id)).strip("._")[:100]
    if not s:
        raise ValueError("Empty tag id")
    return s


def _atomic_write(path: str, data: bytes):
    d = os.path.dirname(path)
    fd, tmp = tempfile.mkstemp(dir=d, prefix=".tmp_")
    try:
        with os.fdopen(fd, "wb") as fh:
            fh.write(data)
        os.replace(tmp, path)
    except BaseException:
        try:
            os.unlink(tmp)
        except OSError:
            pass
        raise


def looks_like_dxf(data: bytes) -> bool:
    head = data[:65536].lstrip()
    if head.startswith(b"AutoCAD Binary DXF"):
        return True
    return head.startswith(b"0") and b"SECTION" in head[:200] or (b"ENTITIES" in head and b"EOF" in data[-64:])


class FolderStore:
    """Stores published tags as <id>.dxf + <id>.json in one folder."""

    def __init__(self, folder: str):
        self.folder = folder
        os.makedirs(folder, exist_ok=True)
        self._lock = threading.Lock()

    def _meta_path(self, sid: str) -> str:
        return os.path.join(self.folder, sid + ".json")

    def dxf_path(self, sid: str) -> str:
        return os.path.join(self.folder, sid + ".dxf")

    def publish(self, tag_id, dxf: Union[bytes, str], title: str = "", filename: str = "",
                meta: Optional[Dict] = None) -> Dict:
        sid = safe_id(tag_id)
        if isinstance(dxf, str) and os.path.isfile(dxf):
            with open(dxf, "rb") as fh:
                data = fh.read()
            filename = filename or os.path.basename(dxf)
        elif isinstance(dxf, str):
            data = dxf.encode("utf-8")
        else:
            data = bytes(dxf)
        if not looks_like_dxf(data):
            raise ValueError("The data for tag %r does not look like a DXF file" % tag_id)
        with self._lock:
            _atomic_write(self.dxf_path(sid), data)
            info = {
                "id": sid,
                "title": title or "Tag %s" % sid,
                "filename": filename or sid + ".dxf",
                "created_at": _now(),
                "size": len(data),
                "sha256": hashlib.sha256(data).hexdigest(),
                "status": "pending",
                "meta": meta or {},
                "history": [{"status": "pending", "at": _now()}],
            }
            _atomic_write(self._meta_path(sid), json.dumps(info, indent=1).encode("utf-8"))
        return info

    def publish_data(self, tag_id, fields: Dict, template: str = "", title: str = "",
                     meta: Optional[Dict] = None) -> Dict:
        sid = safe_id(tag_id)
        clean = {str(k): "" if v is None else str(v) for k, v in (fields or {}).items()}
        if not clean:
            raise ValueError("fields must not be empty")
        with self._lock:
            info = {
                "id": sid,
                "kind": "data",
                "title": title or "Tag %s" % sid,
                "template": template or "",
                "fields": clean,
                "created_at": _now(),
                "status": "pending",
                "meta": meta or {},
                "history": [{"status": "pending", "at": _now()}],
            }
            _atomic_write(self._meta_path(sid), json.dumps(info, indent=1, ensure_ascii=False).encode("utf-8"))
            try:
                os.remove(self.dxf_path(sid))      # a re-published tag switches from DXF to data
            except OSError:
                pass
        return info

    def _read(self, sid: str) -> Optional[Dict]:
        try:
            with open(self._meta_path(sid), "r", encoding="utf-8") as fh:
                return json.load(fh)
        except (OSError, ValueError):
            if os.path.isfile(self.dxf_path(sid)):  # a DXF dropped in without metadata
                st = os.stat(self.dxf_path(sid))
                return {"id": sid, "title": sid, "filename": sid + ".dxf", "size": st.st_size, "status": "pending",
                        "created_at": datetime.fromtimestamp(st.st_mtime, timezone.utc).replace(microsecond=0).isoformat(),
                        "meta": {}, "history": []}
            return None

    def list(self, status: str = "pending", limit: int = 100) -> List[Dict]:
        ids = set()
        for fn in os.listdir(self.folder):
            if fn.startswith("."):
                continue
            base, ext = os.path.splitext(fn)
            if ext.lower() in (".dxf", ".json"):
                ids.add(base)
        out = []
        for sid in ids:
            info = self._read(sid)
            if info is None:
                continue
            if info.get("kind", "dxf") == "dxf" and not os.path.isfile(self.dxf_path(sid)):
                continue
            if status != "all" and info.get("status", "pending") != status:
                continue
            out.append(info)
        out.sort(key=lambda t: (t.get("created_at", ""), t.get("id", "")), reverse=True)
        return out[:limit]

    def get(self, sid: str) -> Optional[Dict]:
        return self._read(sid)

    def dxf(self, sid: str) -> str:
        return self.dxf_path(sid)

    def set_status(self, sid: str, status: str, info: Dict):
        with self._lock:
            meta = self._read(sid)
            if meta is None:
                return False
            meta["status"] = status
            entry = {"status": status, "at": _now()}
            entry.update({k: str(v)[:200] for k, v in info.items() if k in ("machine", "message", "count")})
            meta.setdefault("history", []).append(entry)
            _atomic_write(self._meta_path(sid), json.dumps(meta, indent=1).encode("utf-8"))
        return True


OLD_PREFIX = "/api/galvoforge"


class LaserDeskBridge:
    def __init__(self, app=None, token: Optional[str] = None, folder: Optional[str] = None,
                 list_tags: Optional[Callable[[str, Optional[str]], List[Dict]]] = None,
                 get_dxf: Optional[Callable[[str], Union[bytes, str]]] = None,
                 on_status: Optional[Callable[[str, str, Dict], None]] = None,
                 url_prefix: str = "/api/laserdesk"):
        self.token = token
        self.store = FolderStore(folder) if folder else None
        self.list_tags = list_tags
        self.get_dxf = get_dxf
        self.on_status = on_status
        if self.store is None and not (list_tags and get_dxf):
            raise ValueError("Give either folder=... or both list_tags= and get_dxf=")
        self.bp = self._blueprint(url_prefix)
        # LaserDesk was called GalvoForge before. Older LaserDesk programs still ask at the old address.
        self.old_bp = self._blueprint(OLD_PREFIX, "galvoforge_bridge") if url_prefix == "/api/laserdesk" else None
        if app is not None:
            self.init_app(app)

    # -- public helpers -------------------------------------------------------
    def publish(self, tag_id, dxf: Union[bytes, str], title: str = "", filename: str = "",
                meta: Optional[Dict] = None) -> Dict:
        """Make a finished tag available to LaserDesk (folder mode)."""
        if self.store is None:
            raise RuntimeError("publish() needs folder mode")
        return self.store.publish(tag_id, dxf, title, filename, meta)

    def publish_data(self, tag_id, fields: Dict, template: str = "", title: str = "",
                     meta: Optional[Dict] = None) -> Dict:
        """Smart template: send only the data; LaserDesk fills it into a saved design."""
        if self.store is None:
            raise RuntimeError("publish_data() needs folder mode")
        return self.store.publish_data(tag_id, fields, template, title, meta)

    def status(self, tag_id) -> Optional[Dict]:
        """Current status + history of a tag (folder mode), e.g. to show
        "Marked on Laser 1 at 14:02" on the certificate page."""
        if self.store is None:
            return None
        return self.store.get(safe_id(tag_id))

    def init_app(self, app):
        if self.token is None:
            self.token = (app.config.get("LASERDESK_TOKEN") or os.environ.get("LASERDESK_TOKEN")
                          or app.config.get("GALVOFORGE_TOKEN") or os.environ.get("GALVOFORGE_TOKEN", ""))
        csrf = app.extensions.get("csrf")  # Flask-WTF CSRFProtect
        for bp in (self.bp, self.old_bp):
            if bp is None:
                continue
            app.register_blueprint(bp)
            if csrf is not None:
                try:
                    csrf.exempt(bp)
                except Exception:
                    pass
        app.extensions["laserdesk_bridge"] = self

    # -- internals ----------------------------------------------------------------
    def _check_auth(self):
        tok = self.token or ""
        if len(tok) < 16:
            abort(503, description="LaserDesk bridge token is not configured (min 16 characters)")
        got = request.headers.get("Authorization", "")
        if got.lower().startswith("bearer "):
            got = got[7:].strip()
        else:
            got = request.headers.get("X-LaserDesk-Token") or request.headers.get("X-GalvoForge-Token", "")
        if not hmac.compare_digest(got.encode("utf-8"), tok.encode("utf-8")):
            abort(401, description="Invalid LaserDesk token")

    def _tag_out(self, t: Dict) -> Dict:
        sid = str(t["id"])
        kind = t.get("kind") or ("data" if t.get("fields") else "dxf")
        out = {
            "id": sid,
            "kind": kind,
            "title": t.get("title") or sid,
            "created_at": t.get("created_at", ""),
            "status": t.get("status", "pending"),
            "meta": t.get("meta", {}),
        }
        if kind == "data":
            out["fields"] = {str(k): "" if v is None else str(v) for k, v in (t.get("fields") or {}).items()}
            out["template"] = t.get("template") or ""
        else:
            out.update({"filename": t.get("filename") or sid + ".dxf", "size": t.get("size"),
                        "sha256": t.get("sha256"), "download_url": "%s/tags/%s/dxf" % (request.blueprint == "galvoforge_bridge" and OLD_PREFIX or self.bp.url_prefix, sid)})
        return out

    def _blueprint(self, prefix: str, name: str = "laserdesk_bridge") -> Blueprint:
        bp = Blueprint(name, __name__, url_prefix=prefix)
        bridge = self

        @bp.before_request
        def _auth():
            bridge._check_auth()

        @bp.errorhandler(401)
        @bp.errorhandler(404)
        @bp.errorhandler(400)
        @bp.errorhandler(503)
        def _err(e):
            return jsonify({"ok": False, "error": getattr(e, "description", str(e))}), e.code

        @bp.get("/ping")
        def ping():
            return jsonify({"ok": True, "service": "laserdesk-bridge", "version": API_VERSION,
                            "site": current_app.config.get("SITE_NAME") or current_app.name, "time": _now()})

        @bp.get("/tags")
        def tags():
            status = request.args.get("status", "pending")
            if status not in STATUSES + ("all",):
                abort(400, description="Unknown status")
            limit = max(1, min(500, request.args.get("limit", 100, type=int)))
            since = request.args.get("since")
            if bridge.store is not None:
                items = bridge.store.list(status, limit)
                if since:
                    items = [t for t in items if t.get("created_at", "") > since]
            else:
                items = list(bridge.list_tags(status, since))[:limit]
            return jsonify({"ok": True, "tags": [bridge._tag_out(t) for t in items]})

        @bp.get("/tags/<tag_id>/dxf")
        def dxf(tag_id):
            sid = safe_id(tag_id)
            if bridge.store is not None:
                info = bridge.store.get(sid)
                path = bridge.store.dxf(sid)
                if info is None or not os.path.isfile(path):
                    abort(404, description="No such tag")
                return send_file(path, mimetype="application/dxf", as_attachment=True,
                                 download_name=info.get("filename") or sid + ".dxf")
            data = bridge.get_dxf(tag_id)
            if data is None:
                abort(404, description="No such tag")
            if isinstance(data, str) and os.path.isfile(data):
                return send_file(data, mimetype="application/dxf", as_attachment=True,
                                 download_name=os.path.basename(data))
            if isinstance(data, str):
                data = data.encode("utf-8")
            import io
            return send_file(io.BytesIO(data), mimetype="application/dxf", as_attachment=True,
                             download_name="%s.dxf" % sid)

        @bp.post("/tags/<tag_id>/status")
        def status(tag_id):
            body = request.get_json(silent=True) or {}
            st = str(body.get("status", ""))
            if st not in STATUSES:
                abort(400, description="status must be one of %s" % ", ".join(STATUSES))
            info = {k: body.get(k) for k in ("machine", "message", "count") if body.get(k) is not None}
            ok = True
            if bridge.store is not None:
                ok = bridge.store.set_status(safe_id(tag_id), st, info)
            if bridge.on_status is not None:
                bridge.on_status(tag_id, st, info)
            if not ok:
                abort(404, description="No such tag")
            return jsonify({"ok": True, "id": tag_id, "status": st})

        return bp


def new_token() -> str:
    """Generate a strong token:  python -c "import laserdesk_bridge as g; print(g.new_token())" """
    import secrets
    return secrets.token_urlsafe(32)


# The name of this add-on before LaserDesk. Websites that import it under the old name keep working.
GalvoForgeBridge = LaserDeskBridge
