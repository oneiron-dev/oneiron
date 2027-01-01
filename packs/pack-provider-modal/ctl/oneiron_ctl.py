"""The control app of the pack `provider.modal`: the one address the pack asks in a Modal workspace.

Modal has no HTTP interface to its sandboxes, so the Owner deploys this file to each workspace (`modal deploy
oneiron_ctl.py`) and keeps the bearer token it checks as the secret `oneiron-ctl-token`. The pack carries this same file
and compares its digest with what `GET /v1/version` answers before it asks for anything else.

This build answers the version alone. Every other path is `501 not_built`: nothing is made, run, read or deleted.
"""
import hashlib
import hmac
import os
from pathlib import Path

import modal

app = modal.App("oneiron-ctl")
image = modal.Image.debian_slim(python_version="3.12").pip_install("fastapi==0.115.6")
SOURCE = hashlib.sha256(Path(__file__).read_bytes()).hexdigest()


@app.function(image=image, secrets=[modal.Secret.from_name("oneiron-ctl-token")], max_containers=1)
@modal.asgi_app(label="oneiron-ctl-api")
def api():
    from fastapi import FastAPI, Request
    from fastapi.responses import JSONResponse

    web = FastAPI(docs_url=None, redoc_url=None, openapi_url=None)
    expected = ("Bearer " + os.environ["ONEIRON_CTL_TOKEN"]).encode()

    @web.middleware("http")
    async def only_the_vault(request: Request, answer):
        given = request.headers.get("authorization", "").encode()
        if not hmac.compare_digest(given, expected):
            return JSONResponse({"error": "login"}, status_code=401)
        return await answer(request)

    @web.get("/v1/version")
    def version():
        return {"app": "oneiron-ctl", "version": 1, "sha256": SOURCE}

    @web.api_route("/{path:path}", methods=["GET", "POST", "DELETE"])
    def not_built(path: str):
        return JSONResponse({"error": "not_built"}, status_code=501)

    return web
