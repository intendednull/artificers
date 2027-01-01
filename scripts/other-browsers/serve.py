from http.server import ThreadingHTTPServer, SimpleHTTPRequestHandler
from functools import partial

class Game(SimpleHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        if self.path != '/telemetry':
            return self.send_error(404)
        print(self.rfile.read(min(65536,int(self.headers['Content-Length']))).decode(),flush=True)
        self.send_response(204)
        self.end_headers()

ThreadingHTTPServer(('127.0.0.1',18080),partial(Game,directory='out/dist')).serve_forever()
