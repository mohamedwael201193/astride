"""A small store that speaks as much of S3 as virtax's pool asks of one, for a try on one computer and for nothing else.

It is the pool of the servers that `kill-it` starts: every disk and every point of a machine lies here, outside of all of
them, as in a cluster it lies in a bucket or on a storage target. It keeps conditions on writes and deletes, as the pool's fence needs them, and
gives each writing a tag of its own. It checks no signature: it listens on this computer's own address alone.

    store.py DIRECTORY PORT CERTIFICATE KEY"""

import itertools
import os
import ssl
import sys
import threading
import urllib.parse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from xml.sax.saxutils import escape

LOCK, TAGS, OBJECTS = threading.Lock(), itertools.count(1), {}


class Asked(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    # A head and its body are two writes: without this the second waits for the other side.
    disable_nagle_algorithm = True
    wbufsize = 1 << 16

    def log_message(self, *_):
        pass

    def says(self, status, body=b"", tag=None, **heads):
        self.send_response(status)
        if tag:
            self.send_header("ETag", tag)
        for name, value in heads.items():
            self.send_header(name.replace("_", "-"), value)
        self.send_header("Content-Length", str(self.size if self.command == "HEAD" else len(body)))
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(body)
        self.wfile.flush()

    def refuses(self, status, code):
        self.size = 0
        self.says(status, f"<?xml version=\"1.0\"?><Error><Code>{code}</Code><Message>{code}</Message></Error>".encode(), Content_Type="application/xml")

    def key(self):
        return urllib.parse.unquote(urllib.parse.urlsplit(self.path).path.lstrip("/"))

    def is_kept(self, key):
        """Whether the conditions of a write or a delete hold, with the lock held."""
        there, wants = OBJECTS.get(key), self.headers.get("If-Match")
        return not (self.headers.get("If-None-Match") == "*" and there) and not (wants and (not there or there[0].strip('"') != wants.strip('"')))

    def do_PUT(self):
        body, key = self.rfile.read(int(self.headers.get("Content-Length") or 0)), self.key()
        if self.headers.get("x-amz-write-offset-bytes"):
            return self.refuses(501, "NotImplemented")
        number = next(TAGS)
        tag, file = f'"{number:032x}"', f"{sys.argv[1]}/{number}"
        with open(file, "wb") as into:
            into.write(body)
        with LOCK:
            kept = self.is_kept(key)
            before = OBJECTS.get(key)
            if kept:
                OBJECTS[key] = (tag, file, len(body))
        # Whoever reads the one before has it open.
        gone = file if not kept else before and before[1]
        if gone:
            os.unlink(gone)
        if not kept:
            return self.refuses(412, "PreconditionFailed")
        self.says(200, tag=tag)

    def do_DELETE(self):
        key = self.key()
        with LOCK:
            kept = self.is_kept(key) or key not in OBJECTS
            before = OBJECTS.pop(key, None) if kept else None
        if before:
            os.unlink(before[1])
        return self.says(204) if kept else self.refuses(412, "PreconditionFailed")

    def do_HEAD(self):
        there = OBJECTS.get(self.key())
        self.size = there[2] if there else 0
        self.says(200 if there else 404, tag=there and there[0])

    def do_GET(self):
        key, query = self.key(), dict(urllib.parse.parse_qsl(urllib.parse.urlsplit(self.path).query))
        if not key:
            return self.lists(query)
        with LOCK:
            there = OBJECTS.get(key)
            if not there:
                return self.refuses(404, "NoSuchKey")
            file = open(there[1], "rb")
        tag, _, size = there
        with file:
            wants = self.headers.get("If-Match")
            if wants and wants.strip('"') != tag.strip('"'):
                return self.refuses(412, "PreconditionFailed")
            asked = self.headers.get("Range")
            if not asked:
                return self.says(200, file.read(), tag)
            begin, _, end = asked.removeprefix("bytes=").partition("-")
            begin, end = int(begin), min(int(end or size - 1), size - 1)
            if begin >= size:
                return self.refuses(416, "InvalidRange")
            file.seek(begin)
            self.says(206, file.read(end - begin + 1), tag, Content_Range=f"bytes {begin}-{end}/{size}")

    def lists(self, query):
        prefix, after, most = query.get("prefix", ""), query.get("continuation-token", ""), 1000
        with LOCK:
            found = sorted((key, one[2]) for key, one in OBJECTS.items() if key.startswith(prefix) and key > after)
        some = found[:most]
        more = f"<NextContinuationToken>{escape(some[-1][0])}</NextContinuationToken>" if len(found) > most else ""
        each = "".join(f"<Contents><Key>{escape(key)}</Key><Size>{size}</Size></Contents>" for key, size in some)
        self.says(200, f"<?xml version=\"1.0\"?><ListBucketResult><IsTruncated>{str(len(found) > most).lower()}</IsTruncated>{more}{each}</ListBucketResult>".encode(), Content_Type="application/xml")


class Store(ThreadingHTTPServer):
    daemon_threads = True
    request_queue_size = 256

    def __init__(self, at, secure):
        super().__init__(at, Asked)
        self.secure = secure

    def finish_request(self, request, client_address):
        # Each greets on a thread of its own: one that says nothing holds up nobody.
        request.settimeout(300)
        with self.secure.wrap_socket(request, server_side=True) as line:
            super().finish_request(line, client_address)

    def handle_error(self, *_):
        # A server that lost its power ends its connections in the middle.
        pass


if __name__ == "__main__":
    os.makedirs(sys.argv[1], exist_ok=True)
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(sys.argv[3], sys.argv[4])
    Store(("127.0.0.1", int(sys.argv[2])), context).serve_forever()
