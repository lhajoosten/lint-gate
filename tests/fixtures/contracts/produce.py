"""Exercise public HTTP failures and two interchangeable storage adapters."""
import json
import os
import sqlite3
import sys
import threading
import urllib.error
import urllib.request
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        try:
            if self.path == '/invalid':
                status, kind = 422, 'validation'
            else:
                raise RuntimeError('simulated internal error')
        except RuntimeError:
            status, kind = 500, 'internal'
        body = json.dumps({'type': kind, 'status': status, 'detail': 'safe description'}).encode()
        self.send_response(status)
        self.send_header('Content-Type', 'application/problem+json')
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, format, *args):
        pass


class DictionaryAdapter:
    def __init__(self):
        self.values = {}

    def save(self, key, value):
        if key in self.values:
            raise ValueError('duplicate')
        self.values[key] = value

    def read(self, key):
        return self.values.get(key)


class SqliteAdapter:
    def __init__(self):
        self.db = sqlite3.connect(':memory:')
        self.db.execute('CREATE TABLE entries (key TEXT PRIMARY KEY, value TEXT)')

    def save(self, key, value):
        if os.environ.get('FIXTURE_OVERWRITE') == 'true':
            self.db.execute('INSERT OR REPLACE INTO entries VALUES (?, ?)', (key, value))
            return
        try:
            self.db.execute('INSERT INTO entries VALUES (?, ?)', (key, value))
        except sqlite3.IntegrityError as error:
            raise ValueError('duplicate') from error

    def read(self, key):
        row = self.db.execute('SELECT value FROM entries WHERE key = ?', (key,)).fetchone()
        return row[0] if row else None


def produce_http(revision):
    server = HTTPServer(('127.0.0.1', 0), Handler)
    thread = threading.Thread(target=server.serve_forever)
    thread.start()
    results = []
    try:
        for name, path in [('validation', 'invalid'), ('unexpected', 'error')]:
            try:
                urllib.request.urlopen(f'http://127.0.0.1:{server.server_port}/{path}')
                raise AssertionError('endpoint unexpectedly succeeded')
            except urllib.error.HTTPError as error:
                results.append({'scenario': name, 'status': error.code,
                                'media_type': error.headers['Content-Type'],
                                'body': json.load(error)})
    finally:
        server.shutdown()
        thread.join()
        server.server_close()
    return {'revision': revision, 'results': results}


def produce_adapters(revision):
    results = []
    for name, cls in [('memory', DictionaryAdapter), ('sqlite', SqliteAdapter)]:
        adapter = cls()
        adapter.save('key', 'value')
        results.append({'adapter': name, 'scenario': 'save-read', 'outcome': adapter.read('key')})
        results.append({'adapter': name, 'scenario': 'missing', 'outcome': adapter.read('missing')})
        try:
            adapter.save('key', 'replacement')
            result = 'accepted'
        except ValueError as error:
            result = str(error)
        results.append({'adapter': name, 'scenario': 'repeated-save', 'outcome': result})
    return {'revision': revision, 'results': results}


revision, destination = sys.argv[1:]
Path(destination, 'http.json').write_text(json.dumps(produce_http(revision)))
Path(destination, 'adapters.json').write_text(json.dumps(produce_adapters(revision)))
