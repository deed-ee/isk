"""Loopback Python reference for the controller HTTP acceptance suite."""

from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json


def transition(state, event, interlock_clear):
    if event == 3:
        return 3
    if state == 3:
        return 4 if event == 4 and interlock_clear else 3
    if event == 2 and state in (1, 2):
        return 4
    if interlock_clear:
        if event == 0 and state in (0, 4):
            return 1
        if event == 1 and state == 1:
            return 2
    return state


def unique(pairs):
    if len(dict(pairs)) != len(pairs):
        raise ValueError("duplicate key")
    return dict(pairs)


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def reply(self, status, **data):
        payload = json.dumps(data).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)

    def do_GET(self):
        if self.path == "/health":
            return self.reply(200, ok=True)
        self.reply(405, error="expected POST")

    def do_POST(self):
        if self.path != "/transition":
            return self.reply(404, error="unknown operation")
        if self.headers.get_content_type() != "application/json":
            return self.reply(415, error="expected application/json")
        try:
            size = int(self.headers.get("Content-Length", "0"))
            if not 0 <= size <= 16384:
                return self.reply(413, error="invalid body length")
            fields = json.loads(self.rfile.read(size), object_pairs_hook=unique)
            if not isinstance(fields, dict):
                raise ValueError()
        except (ValueError, RecursionError):
            return self.reply(400, error="invalid JSON object")
        if (fields.keys() != {"state", "event", "interlock_clear"}
                or type(fields["interlock_clear"]) is not bool
                or any(type(fields[k]) is not int or not 0 <= fields[k] <= 4
                       for k in ("state", "event"))):
            return self.reply(422, error="expected state/event IDs 0..4 and a boolean interlock_clear")
        self.reply(200, next_state=transition(**fields))


if __name__ == "__main__":
    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
        print(json.dumps({"listening": f"http://127.0.0.1:{server.server_port}"}), flush=True)
        server.serve_forever()
