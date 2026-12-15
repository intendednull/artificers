"""Offline tests of the restricted Artificers reader. No real notes or keys."""
from datetime import datetime,timezone
from pathlib import Path
from tempfile import TemporaryDirectory
import json
import runpy
import unittest

reader = runpy.run_path(str(Path(__file__).with_name('feedback-inbox.py')))
Error = reader['InboxError']
PREFIX = reader['PREFIX']
FIRST = PREFIX + '1800000000-' + 'a'*32 + '.json'
SECOND = PREFIX + '1799999999-' + 'b'*32 + '.json'


class Fixture(reader['Reader']):
    def __init__(self):
        self.queries = []

    def fetch(self, key='',query=None,maximum=8192):
        if not key:
            self.queries.append(query.copy())
            if len(self.queries)==1:
                return f'<ListBucketResult xmlns="urn:storage"><IsTruncated>true</IsTruncated><NextContinuationToken>page/2</NextContinuationToken><Contents><Key>{SECOND}</Key></Contents><Contents><Key>other/private</Key></Contents></ListBucketResult>'.encode()
            return f'<ListBucketResult><Contents><Key>{FIRST}</Key></Contents><Contents><Key>{SECOND}</Key></Contents></ListBucketResult>'.encode()
        if key==SECOND:
            return b'{"version":false}'
        return json.dumps({'version':1,'submitted_at':int(datetime(2026,12,15,tzinfo=timezone.utc).timestamp()),'note':{
            'message':'<script>alert(1)</script> & tea\nAnother line.', 'kind':'idea',
            'details':{'layout':'touch','area':'lab','build':'abc123def789abcc'}}}).encode()


class TestInbox(unittest.TestCase):
    def test_prefix_pagination_newest_first(self):
        viewer=Fixture()
        self.assertEqual(viewer.keys(),[FIRST,SECOND])
        self.assertEqual(viewer.queries[1]['continuation-token'],'page/2')
        self.assertTrue(all(p['prefix']==PREFIX for p in viewer.queries))

    def test_literal_text_and_invalid_records(self):
        viewer=Fixture()
        html=reader['inbox'](viewer,viewer.keys())
        self.assertNotIn('<script',html)
        self.assertIn('&lt;script&gt;',html)
        self.assertIn('1 unreadable',html)
        self.assertIn('Lab · Touch · Build abc123def789abcc',html)
        self.assertIn("default-src 'none'",html)
        self.assertIn('No feedback yet',reader['inbox'](viewer,[]))
        for key in ['../outside',PREFIX+'nested/file',PREFIX+'bad?response-header=1']:
            with self.assertRaises(Error):
                reader['render_report'](key,b'{}')

    def test_private_output_is_not_a_credential_or_arbitrary_file(self):
        with TemporaryDirectory() as directory:
            p=Path(directory)
            secret=p/'key.html'
            secret.write_text('example only')
            with self.assertRaises(Error):
                reader['private_path'](secret,present=True)
            secret.chmod(0o600)
            with self.assertRaises(Error):
                reader['save_page'](secret,'new text',secret)
            out=p/'inbox.html'
            out.symlink_to(secret)
            with self.assertRaises(Error):
                reader['save_page'](out,'not allowed',secret)
            out.unlink()
            out.write_text('prior')
            out.chmod(0o600)
            with self.assertRaises(Error):
                reader['save_page'](out,'new text',secret)
            out.unlink()
            for _ in range(2):
                reader['save_page'](out,reader['inbox'](Fixture(),[]),secret)
                self.assertEqual(out.stat().st_mode&0o777,0o600)
            self.assertEqual(secret.read_text(),'example only')


if __name__ == '__main__':
    unittest.main()
